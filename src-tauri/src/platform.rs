// SPDX-License-Identifier: GPL-3.0-or-later

use std::fs::Metadata;
use std::io;

#[cfg(windows)]
pub fn is_redirected_directory(metadata: &Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

#[cfg(not(windows))]
pub fn is_redirected_directory(metadata: &Metadata) -> bool {
    metadata.file_type().is_symlink()
}

#[cfg(windows)]
pub fn apple_service_status() -> &'static str {
    use std::ptr::null;
    use windows_sys::Win32::Foundation::ERROR_SERVICE_DOES_NOT_EXIST;
    use windows_sys::Win32::System::Services::{
        CloseServiceHandle, OpenSCManagerW, OpenServiceW, QueryServiceStatus,
        SC_HANDLE, SC_MANAGER_CONNECT, SERVICE_QUERY_STATUS, SERVICE_RUNNING,
        SERVICE_STATUS, SERVICE_STOPPED,
    };

    struct ServiceHandle(SC_HANDLE);
    impl Drop for ServiceHandle {
        fn drop(&mut self) {
            // The wrappers below are created only for valid handles returned by SCM.
            unsafe { CloseServiceHandle(self.0); }
        }
    }

    let manager = unsafe { OpenSCManagerW(null(), null(), SC_MANAGER_CONNECT) };
    if manager.is_null() {
        return "unavailable";
    }
    let manager = ServiceHandle(manager);
    let service_name: Vec<u16> = "Apple Mobile Device Service\0".encode_utf16().collect();
    let service = unsafe { OpenServiceW(manager.0, service_name.as_ptr(), SERVICE_QUERY_STATUS) };
    if service.is_null() {
        return if io::Error::last_os_error().raw_os_error() == Some(ERROR_SERVICE_DOES_NOT_EXIST as i32) {
            "missing"
        } else {
            "unavailable"
        };
    }
    let service = ServiceHandle(service);
    let mut status = SERVICE_STATUS::default();
    if unsafe { QueryServiceStatus(service.0, &mut status) } == 0 {
        return "unavailable";
    }
    match status.dwCurrentState {
        SERVICE_RUNNING => "running",
        SERVICE_STOPPED => "stopped",
        _ => "transitioning",
    }
}

#[cfg(not(windows))]
pub fn apple_service_status() -> &'static str {
    "unavailable"
}

pub const DEVELOPER_URL: &str = "https://github.com/KamiyaShizumi";
pub const COVERAGE_URL: &str = "https://checkcoverage.apple.com/";

#[cfg(windows)]
pub fn open_link(url: &'static str) -> io::Result<()> {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let action: Vec<u16> = "open\0".encode_utf16().collect();
    let url: Vec<u16> = url.encode_utf16().chain(std::iter::once(0)).collect();
    let result = unsafe {
        ShellExecuteW(null_mut(), action.as_ptr(), url.as_ptr(), null(), null(), SW_SHOWNORMAL)
    };
    if result as isize > 32 {
        Ok(())
    } else {
        Err(io::Error::other("The default browser could not be opened"))
    }
}

#[cfg(not(windows))]
pub fn open_link(_: &'static str) -> io::Result<()> {
    Err(io::Error::new(io::ErrorKind::Unsupported, "Browser launch requires Windows"))
}

#[cfg(windows)]
pub(crate) fn certificate_subject_name(der: &[u8]) -> Option<String> {
    use windows_sys::Win32::Security::Cryptography::{
        CERT_CONTEXT, CERT_NAME_ATTR_TYPE, CertCreateCertificateContext, CertFreeCertificateContext,
        CertGetNameStringW, X509_ASN_ENCODING,
    };
    if der.is_empty() || der.len() > 64 * 1024 { return None; }
    struct Certificate(*const CERT_CONTEXT);
    impl Drop for Certificate {
        fn drop(&mut self) {
            unsafe { CertFreeCertificateContext(self.0); }
        }
    }
    let certificate = unsafe { CertCreateCertificateContext(X509_ASN_ENCODING, der.as_ptr(), der.len() as u32) };
    if certificate.is_null() { return None; }
    let certificate = Certificate(certificate);
    let mut name = [0_u16; 96];
    let size = unsafe {
        CertGetNameStringW(certificate.0, CERT_NAME_ATTR_TYPE, 0,
            c"2.5.4.3".as_ptr().cast(), name.as_mut_ptr(), name.len() as u32)
    } as usize;
    if !(2..name.len()).contains(&size) { return None; }
    String::from_utf16(&name[..size - 1]).ok()
}

#[cfg(not(windows))]
pub(crate) fn certificate_subject_name(_: &[u8]) -> Option<String> { None }
