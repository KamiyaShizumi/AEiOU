// SPDX-License-Identifier: GPL-3.0-or-later

use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::State;

use crate::{Desktop, backup::BackupError, usb::{UsbMux, valid_identifier}};

#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Speed { Low, Full, High, Super, SuperPlus, Unknown, Disconnected }

#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Source { HubEx, HubExV2 }

#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum DeviceCapability { Super, SuperPlus }

#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Link {
    speed: Speed,
    source: Option<Source>,
    port_supports_usb3: Option<bool>,
    device_capability: Option<DeviceCapability>,
    port_is_usb_c: Option<bool>,
}

impl Link {
    pub(crate) fn report_fields(self, chinese: bool) -> [&'static str; 5] {
        let unknown = if chinese { "未取得" } else { "Unavailable" };
        let speed = match self.speed {
            Speed::Low => "1.5 Mb/s", Speed::Full => "12 Mb/s", Speed::High => "480 Mb/s",
            Speed::Super => "SuperSpeed (≥5 Gb/s)", Speed::SuperPlus => "SuperSpeedPlus (≥10 Gb/s)",
            Speed::Unknown | Speed::Disconnected => unknown,
        };
        let source = match self.source {
            Some(Source::HubEx) => "Windows USB hub (EX)",
            Some(Source::HubExV2) => "Windows USB hub (EX_V2)",
            None => unknown,
        };
        let port = match self.port_supports_usb3 {
            Some(true) => if chinese { "报告支持 USB 3.x" } else { "Reports USB 3.x support" },
            Some(false) => if chinese { "未报告 USB 3.x" } else { "USB 3.x support unreported" },
            None => unknown,
        };
        let capability = match self.device_capability {
            Some(DeviceCapability::SuperPlus) => "SuperSpeedPlus (≥10 Gb/s)",
            Some(DeviceCapability::Super) => "SuperSpeed (≥5 Gb/s)",
            None => unknown,
        };
        let connector = if self.port_is_usb_c == Some(true) { "USB-C" } else { unknown };
        [speed, source, port, capability, connector]
    }

    fn empty(speed: Speed) -> Self {
        Self { speed, source: None, port_supports_usb3: None, device_capability: None, port_is_usb_c: None }
    }
}

#[derive(Clone, Copy)]
struct Port { ex_speed: u8, v2: Option<(u32, u32)>, connector_flags: Option<u32> }

impl Port {
    fn link(self) -> Link {
        let (speed, source) = match (self.ex_speed, self.v2.map(|(flags, _)| flags)) {
            (_, Some(flags)) if flags & 4 != 0 && flags & 1 == 0 => (Speed::Unknown, None),
            (_, Some(flags)) if flags & 4 != 0 => (Speed::SuperPlus, Some(Source::HubExV2)),
            (_, Some(flags)) if flags & 1 != 0 => (Speed::Super, Some(Source::HubExV2)),
            // EX by itself can describe a SuperSpeed device as HighSpeed.
            (0, _) => (Speed::Low, Some(Source::HubEx)),
            (1, _) => (Speed::Full, Some(Source::HubEx)),
            (2, Some(_)) => (Speed::High, Some(Source::HubExV2)),
            _ => (Speed::Unknown, None),
        };
        // Capability bits describe the attached device; operating bits describe this connection.
        let device_capability = match self.v2.map(|(flags, _)| flags & 0b1010) {
            Some(0b1010) => Some(DeviceCapability::SuperPlus),
            Some(0b0010) => Some(DeviceCapability::Super),
            _ => None,
        };
        Link {
            speed, source, device_capability,
            port_supports_usb3: self.v2.map(|(_, protocols)| protocols & 4 != 0),
            // A clear Type-C bit does not identify a connector shape.
            port_is_usb_c: self.connector_flags.filter(|flags| flags & 8 != 0).map(|_| true),
        }
    }
}

struct Match {
    identifier: String,
    port: Port,
}

fn identifier(serial: &str) -> Option<String> {
    valid_identifier(serial).then(|| serial.replace('-', "").to_ascii_lowercase())
}

fn associate(target: &str, matches: impl IntoIterator<Item = Match>) -> Link {
    let Some(key) = identifier(target) else { return Link::empty(Speed::Unknown); };
    let mut candidates = matches.into_iter().filter(|item| identifier(&item.identifier).as_ref() == Some(&key));
    let first = candidates.next();
    if candidates.next().is_some() { return Link::empty(Speed::Unknown); }
    first.map_or(Link::empty(Speed::Unknown), |item| item.port.link())
}

#[tauri::command]
pub(crate) async fn read_usb_link(desktop: State<'_, Desktop>, device_id: String) -> Result<Link, BackupError> {
    if desktop.workflow_audit == Some("links") {
        if device_id == "fixture-link-usb2" { tokio::time::sleep(Duration::from_millis(750)).await; }
        return fixture(&device_id);
    }
    if desktop.photo_preview { return Err(BackupError::OperationUnavailable); }
    let target = match desktop.devices.details_target(&device_id) {
        Err(BackupError::DeviceDisconnected | BackupError::DeviceNotFound) => return Ok(Link::empty(Speed::Disconnected)),
        other => other?,
    };
    let _permit = desktop.link_slot.clone().try_acquire_owned().map_err(|_| BackupError::TaskInProgress)?;
    let mux = UsbMux::default();
    let mut attached = match tokio::time::timeout(Duration::from_secs(3), mux.devices()).await {
        Ok(Ok(devices)) => devices.into_iter(),
        _ => return Ok(Link::empty(Speed::Unknown)),
    };
    if !attached.any(|candidate| candidate == target) { return Ok(Link::empty(Speed::Disconnected)); }
    let key = target.udid.clone();
    let scan = tauri::async_runtime::spawn_blocking(move || {
        let _permit = _permit;
        system_link(&key)
    });
    let value = match tokio::time::timeout(Duration::from_secs(5), scan).await {
        Ok(Ok(value)) => value,
        _ => return Ok(Link::empty(Speed::Unknown)),
    };
    match tokio::time::timeout(Duration::from_secs(3), mux.devices()).await {
        Ok(Ok(devices)) if devices.iter().any(|candidate| candidate == &target) => Ok(value),
        Ok(Ok(_)) => Ok(Link::empty(Speed::Disconnected)),
        _ => Ok(Link::empty(Speed::Unknown)),
    }
}

const A: &str = "AAAAAAAA-000000000000000A";
const B: &str = "BBBBBBBB-000000000000000B";
const C: &str = "CCCCCCCC-000000000000000C";

fn fixture(id: &str) -> Result<Link, BackupError> {
    let target = match id {
        "fixture-link-usb2" => A,
        "fixture-link-super" => B,
        "fixture-link-unknown" => C,
        "fixture-link-disconnected" => return Ok(Link::empty(Speed::Disconnected)),
        _ => return Err(BackupError::DeviceNotFound),
    };
    Ok(associate(target, [
        Match { identifier: A.replace('-', ""), port: Port { ex_speed: 2, v2: Some((0b0010, 7)), connector_flags: Some(9) } },
        Match { identifier: B.into(), port: Port { ex_speed: 2, v2: Some((0b1011, 7)), connector_flags: Some(1) } },
        Match { identifier: C.into(), port: Port { ex_speed: 2, v2: None, connector_flags: Some(9) } },
    ]))
}

#[cfg(not(windows))]
fn system_link(_: &str) -> Link { Link::empty(Speed::Unknown) }

#[cfg(windows)]
fn system_link(target: &str) -> Link {
    use std::{ffi::c_void, ptr::null};
    use windows_sys::Win32::{
        Devices::{DeviceAndDriverInstallation::*, Usb::*},
        Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE, GENERIC_WRITE},
        Storage::FileSystem::{CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING},
        System::IO::DeviceIoControl,
    };

    struct Hub(HANDLE);
    impl Drop for Hub { fn drop(&mut self) { unsafe { CloseHandle(self.0); } } }

    impl Hub {
        fn open(path: &[u16]) -> Option<Self> {
            // USBView opens the hub for DeviceIoControl. All operations below are GET requests.
            let handle = unsafe { CreateFileW(path.as_ptr(), GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE,
                null(), OPEN_EXISTING, 0, std::ptr::null_mut()) };
            (handle != INVALID_HANDLE_VALUE).then(|| Self(handle))
        }

        fn ioctl<T>(&self, request: u32, value: &mut T, input: usize, min_output: usize) -> Option<usize> {
            let mut written = 0;
            let buffer = std::ptr::from_mut(value).cast::<c_void>();
            let ok = unsafe { DeviceIoControl(self.0, request, buffer, input as u32, buffer,
                size_of::<T>() as u32, &mut written, std::ptr::null_mut()) };
            let written = written as usize;
            (ok != 0 && (min_output..=size_of::<T>()).contains(&written)).then_some(written)
        }

        fn port_count(&self) -> Option<u8> {
            let mut node = USB_NODE_INFORMATION { NodeType: UsbHub, ..Default::default() };
            self.ioctl(IOCTL_USB_GET_NODE_INFORMATION, &mut node, size_of::<USB_NODE_INFORMATION>(), size_of::<USB_NODE_INFORMATION>())?;
            Some(unsafe { node.u.HubInformation.HubDescriptor.bNumberOfPorts })
        }

        fn apple_port(&self, port: u32) -> Option<(u8, u8)> {
            #[repr(C)]
            struct Response {
                info: USB_NODE_CONNECTION_INFORMATION_EX,
                pipes: [USB_PIPE_INFO; 30],
            }
            let mut data = Response { info: USB_NODE_CONNECTION_INFORMATION_EX { ConnectionIndex: port, ..Default::default() },
                pipes: [USB_PIPE_INFO::default(); 30] };
            self.ioctl(IOCTL_USB_GET_NODE_CONNECTION_INFORMATION_EX, &mut data, size_of::<Response>(),
                std::mem::offset_of!(USB_NODE_CONNECTION_INFORMATION_EX, PipeList))?;
            let info = data.info;
            (info.ConnectionStatus == DeviceConnected && !info.DeviceIsHub && info.DeviceDescriptor.idVendor == 0x05ac
                && info.DeviceDescriptor.iSerialNumber != 0).then_some((info.DeviceDescriptor.iSerialNumber, info.Speed))
        }

        fn v2(&self, port: u32) -> Option<(u32, u32)> {
            let len = size_of::<USB_NODE_CONNECTION_INFORMATION_EX_V2>();
            let mut data = USB_NODE_CONNECTION_INFORMATION_EX_V2 {
                ConnectionIndex: port, Length: len as u32,
                SupportedUsbProtocols: USB_PROTOCOLS { ul: 4 }, ..Default::default()
            };
            self.ioctl(IOCTL_USB_GET_NODE_CONNECTION_INFORMATION_EX_V2, &mut data, len, len)?;
            if data.ConnectionIndex != port || data.Length as usize != len { return None; }
            Some(unsafe { (data.Flags.ul, data.SupportedUsbProtocols.ul) })
        }

        fn connector(&self, port: u32) -> Option<u32> {
            let len = size_of::<USB_PORT_CONNECTOR_PROPERTIES>();
            let mut query = USB_PORT_CONNECTOR_PROPERTIES { ConnectionIndex: port, ..Default::default() };
            self.ioctl(IOCTL_USB_GET_PORT_CONNECTOR_PROPERTIES, &mut query, len, len)?;
            let expected = query.ActualLength as usize;
            if query.ConnectionIndex != port || !(len..=4096).contains(&expected) { return None; }
            if expected == len { return Some(unsafe { query.UsbPortProperties.ul }); }
            // The returned companion name is not needed, but the second request requires space for it.
            let mut words = vec![0_u32; expected.div_ceil(size_of::<u32>())];
            let header = words.as_mut_ptr().cast::<USB_PORT_CONNECTOR_PROPERTIES>();
            unsafe { header.write(query); }
            let mut written = 0;
            let ok = unsafe { DeviceIoControl(
                self.0, IOCTL_USB_GET_PORT_CONNECTOR_PROPERTIES, header.cast(), expected as u32,
                header.cast(), expected as u32, &mut written, std::ptr::null_mut(),
            ) };
            if ok == 0 || written as usize != expected { return None; }
            let data = unsafe { header.read() };
            (data.ConnectionIndex == port && data.ActualLength as usize == expected)
                .then(|| unsafe { data.UsbPortProperties.ul })
        }

        fn string_units(&self, port: u32, index: u8, language: u16) -> Option<Vec<u16>> {
            // USB_DESCRIPTOR_REQUEST has a variable-length byte array after the setup packet.
            const HEADER: usize = std::mem::offset_of!(USB_DESCRIPTOR_REQUEST, Data);
            let mut bytes = [0_u8; HEADER + 254];
            bytes[..4].copy_from_slice(&port.to_le_bytes());
            bytes[4] = 0x80; // Standard request, device-to-host, recipient device.
            bytes[5] = USB_REQUEST_GET_DESCRIPTOR as u8;
            bytes[6] = index;
            bytes[7] = USB_STRING_DESCRIPTOR_TYPE as u8;
            bytes[8..10].copy_from_slice(&language.to_le_bytes());
            bytes[10..12].copy_from_slice(&254_u16.to_le_bytes());
            let capacity = bytes.len();
            let count = self.ioctl(IOCTL_USB_GET_DESCRIPTOR_FROM_NODE_CONNECTION, &mut bytes, capacity, HEADER + 2)?;
            let size = bytes[HEADER] as usize;
            if bytes[HEADER+1] != USB_STRING_DESCRIPTOR_TYPE as u8 || !(2..=count - HEADER).contains(&size)
                || size % 2 != 0 { return None; }
            Some(bytes[HEADER + 2..HEADER + size].chunks_exact(2)
                .map(|unit| u16::from_le_bytes([unit[0], unit[1]])).collect())
        }

        fn serial(&self, port: u32, index: u8) -> Option<String> {
            let languages = self.string_units(port, 0, 0)?;
            for language in languages.into_iter().take(8) {
                if let Some(serial) = self.string_units(port, index, language)
                    .and_then(|units| String::from_utf16(&units).ok()).filter(|s| identifier(s).is_some())
                {
                    return Some(serial);
                }
            }
            None
        }
    }

    let mut len = 0;
    let status = unsafe { CM_Get_Device_Interface_List_SizeW(&mut len, &GUID_DEVINTERFACE_USB_HUB,
        null(), CM_GET_DEVICE_INTERFACE_LIST_PRESENT) };
    if status != CR_SUCCESS || !(1..=65536).contains(&len) { return Link::empty(Speed::Unknown); }
    let mut paths = vec![0_u16; len as usize];
    let status = unsafe { CM_Get_Device_Interface_ListW(&GUID_DEVINTERFACE_USB_HUB, null(),
        paths.as_mut_ptr(), len, CM_GET_DEVICE_INTERFACE_LIST_PRESENT) };
    if status != CR_SUCCESS { return Link::empty(Speed::Unknown); }
    let mut matches = Vec::new();
    let mut paths = paths.split_inclusive(|unit| *unit == 0).take_while(|name| name.len() > 1);
    let key = identifier(target);
    for path in paths.by_ref().take(48) {
        let Some(hub) = Hub::open(path) else { continue; };
        let Some(count) = hub.port_count() else { continue; };
        for port in 1..=u32::from(count) {
            let Some((index, speed)) = hub.apple_port(port) else { continue; };
            let Some(serial) = hub.serial(port, index) else { continue; };
            if identifier(&serial) != key { continue; }
            let v2 = hub.v2(port);
            let connector_flags = hub.connector(port);
            // Confirm the same Apple endpoint still occupies the port after reading the hub.
            if hub.apple_port(port) != Some((index, speed)) || hub.serial(port, index).as_ref() != Some(&serial) {
                return Link::empty(Speed::Unknown);
            }
            matches.push(Match { identifier: serial, port: Port { ex_speed: speed, v2, connector_flags } });
        }
    }
    if paths.next().is_some() { return Link::empty(Speed::Unknown); }
    associate(target, matches)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selects_the_matching_apple_link_and_keeps_speed_and_port_capability_distinct() {
        let fast_port = fixture("fixture-link-usb2").ok().unwrap();
        assert_eq!(fast_port.speed, Speed::High);
        assert_eq!(fast_port.port_supports_usb3, Some(true));
        assert_eq!(fast_port.device_capability, Some(DeviceCapability::Super));
        assert_eq!(fast_port.port_is_usb_c, Some(true));
        let fast_device = fixture("fixture-link-super").unwrap_or_else(|_| panic!("SuperSpeed fixture"));
        assert_eq!(fast_device.speed, Speed::Super);
        assert_eq!(fast_device.device_capability, Some(DeviceCapability::SuperPlus));
        assert_eq!(fast_device.port_is_usb_c, None);
        let missing_speed = fixture("fixture-link-unknown").ok().unwrap();
        assert_eq!(missing_speed.speed, Speed::Unknown);
        assert_eq!(missing_speed.device_capability, None);
        assert_eq!(missing_speed.port_is_usb_c, Some(true));
        assert_eq!(fixture("fixture-link-disconnected").ok().unwrap().speed, Speed::Disconnected);
        let super_plus = Port { ex_speed: 2, v2: Some((15, 7)), connector_flags: None };
        assert_eq!(super_plus.link().speed, Speed::SuperPlus);
        let duplicates = (0..2).map(|_| Match { identifier: A.into(), port: super_plus });
        assert_eq!(associate(A, duplicates), Link::empty(Speed::Unknown));
        assert_eq!(associate(B, []), Link::empty(Speed::Unknown));
    }
}
