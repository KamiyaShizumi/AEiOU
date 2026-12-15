// SPDX-License-Identifier: GPL-3.0-or-later

use std::io;
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use ios_core::{PairRecord, PairRecordError};
use plist::{Dictionary, Value};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{WebPkiSupportedAlgorithms, verify_tls12_signature, verify_tls13_signature};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, ServerName, UnixTime, pem::PemObject};
use rustls::{CertificateError, ClientConfig, DigitallySignedStruct, SignatureScheme};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio_rustls::{TlsConnector, client::TlsStream};
use zeroize::Zeroizing;

pub(crate) const DISCOVERY_TIMEOUT: Duration = Duration::from_secs(3);
const MAX_FRAME: usize = 4 * 1024 * 1024;
const LOCKDOWN_PORT: u16 = 62078;
const BATTERY_DOMAIN: &str = "com.apple.mobile.battery";
const BACKUP_DOMAIN: &str = "com.apple.mobile.backup";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct UsbDevice {
    pub mux_id: u32,
    pub udid: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LinkError {
    Unavailable,
    Disconnected,
    TrustRequired,
    Locked,
    ServiceProhibited,
    InvalidService,
    InvalidResponse,
}

impl From<io::Error> for LinkError {
    fn from(error: io::Error) -> Self {
        match error.kind() {
            io::ErrorKind::ConnectionReset
            | io::ErrorKind::ConnectionAborted
            | io::ErrorKind::BrokenPipe
            | io::ErrorKind::UnexpectedEof => Self::Disconnected,
            _ => Self::Unavailable,
        }
    }
}

pub(crate) trait DeviceStream: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> DeviceStream for T {}
pub(crate) type DeviceLink = Box<dyn DeviceStream>;

#[derive(Clone, Copy)]
pub(crate) struct UsbMux {
    address: SocketAddr,
    allow_system_record: bool,
}

impl Default for UsbMux {
    fn default() -> Self {
        Self {
            address: (Ipv4Addr::LOCALHOST, 27015).into(),
            allow_system_record: cfg!(windows),
        }
    }
}

fn fields<const N: usize>(values: [(&str, Value); N]) -> Dictionary {
    values.into_iter().map(|(key, value)| (key.to_owned(), value)).collect()
}

pub(crate) fn valid_identifier(value: &str) -> bool {
    (16..=64).contains(&value.len())
        && value.bytes().filter(|byte| byte.is_ascii_hexdigit()).count() >= 16
        && value.bytes().all(|byte| byte.is_ascii_hexdigit() || byte == b'-')
}

impl UsbMux {
    async fn request(
        self,
        operation: &str,
        mut request: Dictionary,
    ) -> Result<(TcpStream, Dictionary), LinkError> {
        let mut socket = TcpStream::connect(self.address).await?;
        for (key, value) in [
            ("MessageType", operation.into()),
            ("ProgName", "AEiOU".into()),
            ("ClientVersionString", "AEiOU".into()),
            ("kLibUSBMuxVersion", 3_u64.into()),
        ] {
            request.insert(key.into(), value);
        }
        let body = encode(&request)?;
        socket.write_u32_le((16 + body.len()) as u32).await?;
        socket.write_u32_le(1).await?;
        socket.write_u32_le(8).await?;
        socket.write_u32_le(1).await?;
        socket.write_all(&body).await?;

        let length = socket.read_u32_le().await? as usize;
        let version = socket.read_u32_le().await?;
        let message_type = socket.read_u32_le().await?;
        let tag = socket.read_u32_le().await?;
        if operation == "Connect" && length == 20 && version == 0 && message_type == 1 && tag == 1 {
            let number = u64::from(socket.read_u32_le().await?);
            return Ok((socket, fields([("Number", number.into())])));
        }
        if length <= 16 || length - 16 > MAX_FRAME || version != 1 || message_type != 8 || tag != 1 {
            return Err(LinkError::InvalidResponse);
        }
        let response = decode(&mut socket, length - 16).await?;
        Ok((socket, response))
    }

    pub(crate) async fn devices(self) -> Result<Vec<UsbDevice>, LinkError> {
        let (_, response) = self.request("ListDevices", Dictionary::new()).await?;
        parse_devices(&response)
    }

    async fn pairing_record(self, device: &UsbDevice) -> Result<PairRecord, LinkError> {
        let (_, mut response) = self
            .request("ReadPairRecord", fields([("PairRecordID", device.udid.as_str().into())]))
            .await?;
        if let Some(Value::Data(bytes)) = response.remove("PairRecordData") {
            return PairRecord::from_bytes(&Zeroizing::new(bytes))
                .map_err(|_| LinkError::InvalidResponse);
        }
        if self.allow_system_record {
            let udid = device.udid.clone();
            return tokio::task::spawn_blocking(move || PairRecord::load(&udid))
                .await
                .map_err(|_| LinkError::Unavailable)?
                .map_err(|error| match error {
                    PairRecordError::NotFound(_) => LinkError::TrustRequired,
                    PairRecordError::Read { source, .. } if source.kind() == io::ErrorKind::NotFound => {
                        LinkError::TrustRequired
                    }
                    _ => LinkError::Unavailable,
                });
        }
        Err(LinkError::TrustRequired)
    }

    async fn tunnel(self, device: &UsbDevice, port: u16) -> Result<TcpStream, LinkError> {
        let (socket, response) = self
            .request(
                "Connect",
                fields([
                    ("DeviceID", u64::from(device.mux_id).into()),
                    ("PortNumber", u64::from(port.to_be()).into()),
                ]),
            )
            .await?;
        match response.get("Number").and_then(Value::as_unsigned_integer) {
            Some(0) => Ok(socket),
            Some(2 | 3) => Err(LinkError::Disconnected),
            Some(_) => Err(LinkError::Unavailable),
            None => Err(LinkError::InvalidResponse),
        }
    }

    pub(crate) async fn lockdown(self, device: &UsbDevice) -> Result<Lockdown, LinkError> {
        let pair = self.pairing_record(device).await?;
        let mut socket = self.tunnel(device, LOCKDOWN_PORT).await?;
        let kind = lockdown_request(&mut socket, "QueryType", Dictionary::new()).await?;
        if kind.get("Type").and_then(Value::as_string) != Some("com.apple.mobile.lockdown") {
            return Err(LinkError::InvalidResponse);
        }
        let response = lockdown_request(
            &mut socket,
            "StartSession",
            fields([
                ("ProtocolVersion", "2".into()),
                ("HostID", pair.host_id.as_str().into()),
                ("SystemBUID", pair.system_buid.as_str().into()),
            ]),
        )
        .await?;
        if response.get("EnableSessionSSL").and_then(Value::as_boolean) != Some(true) {
            return Err(LinkError::InvalidResponse);
        }
        let session_id = response
            .get("SessionID")
            .and_then(Value::as_string)
            .filter(|value| !value.is_empty() && value.len() <= 128)
            .ok_or(LinkError::InvalidResponse)?
            .to_owned();
        let tls = paired_tls(&pair)?;
        let stream = tls.connect(server_name(), socket).await?;
        let mut lockdown = Lockdown { stream, session_id, mux: self, target: device.clone(), tls };
        let identifier = lockdown.value("UniqueDeviceID", None).await?;
        if !identifier.as_ref().and_then(Value::as_string)
            .is_some_and(|identifier| identifier.eq_ignore_ascii_case(&device.udid))
        {
            return Err(LinkError::InvalidResponse);
        }
        Ok(lockdown)
    }
}

fn parse_devices(response: &Dictionary) -> Result<Vec<UsbDevice>, LinkError> {
    let entries = response.get("DeviceList").and_then(Value::as_array)
        .ok_or(LinkError::InvalidResponse)?;
    let mut devices = Vec::new();
    for entry in entries {
        let entry = entry.as_dictionary().ok_or(LinkError::InvalidResponse)?;
        let properties = entry.get("Properties").and_then(Value::as_dictionary)
            .ok_or(LinkError::InvalidResponse)?;
        if properties.get("ConnectionType").and_then(Value::as_string) != Some("USB") {
            continue;
        }
        let udid = properties.get("SerialNumber").and_then(Value::as_string)
            .filter(|value| valid_identifier(value)).ok_or(LinkError::InvalidResponse)?;
        let mux_id = entry.get("DeviceID").and_then(Value::as_unsigned_integer)
            .and_then(|value| u32::try_from(value).ok()).filter(|value| *value != 0)
            .ok_or(LinkError::InvalidResponse)?;
        if !devices.iter().any(|device: &UsbDevice| device.udid.eq_ignore_ascii_case(udid)) {
            devices.push(UsbDevice { mux_id, udid: udid.to_owned() });
        }
        if devices.len() >= 32 {
            break;
        }
    }
    Ok(devices)
}

fn encode(request: &Dictionary) -> Result<Vec<u8>, LinkError> {
    let mut body = Vec::new();
    plist::to_writer_xml(&mut body, request).map_err(|_| LinkError::InvalidResponse)?;
    if body.len() > MAX_FRAME {
        return Err(LinkError::InvalidResponse);
    }
    Ok(body)
}

async fn decode(stream: &mut (impl AsyncRead + Unpin), length: usize) -> Result<Dictionary, LinkError> {
    if length == 0 || length > MAX_FRAME {
        return Err(LinkError::InvalidResponse);
    }
    let mut body = Zeroizing::new(vec![0; length]);
    stream.read_exact(&mut body).await?;
    plist::from_bytes(&body).map_err(|_| LinkError::InvalidResponse)
}

async fn lockdown_request(
    stream: &mut (impl AsyncRead + AsyncWrite + Unpin),
    operation: &str,
    mut request: Dictionary,
) -> Result<Dictionary, LinkError> {
    request.insert("Label".into(), "AEiOU".into());
    request.insert("Request".into(), operation.into());
    let reply = exchange_plist(stream, &request).await?;
    validate_lockdown_reply(operation, reply)
}

pub(crate) fn validate_lockdown_reply(operation: &str, reply: Dictionary) -> Result<Dictionary, LinkError> {
    match reply.get("Error").and_then(Value::as_string) {
        None => Ok(reply),
        Some("InvalidHostID" | "UserDeniedPairing" | "NotPaired" | "PairingDialogResponsePending") => {
            Err(LinkError::TrustRequired)
        }
        Some("PasswordProtected" | "DeviceLocked") => Err(LinkError::Locked),
        Some("ServiceProhibited") if operation == "StartService" => Err(LinkError::ServiceProhibited),
        Some("InvalidService") if operation == "StartService" => Err(LinkError::InvalidService),
        Some(_) => Err(LinkError::Unavailable),
    }
}

pub(crate) async fn exchange_plist(
    stream: &mut (impl AsyncRead + AsyncWrite + Unpin),
    request: &Dictionary,
) -> Result<Dictionary, LinkError> {
    send_plist(stream, request).await?;
    receive_plist(stream, &mut (MAX_FRAME + 4)).await
}

pub(crate) async fn send_plist(
    stream: &mut (impl AsyncWrite + Unpin), request: &Dictionary,
) -> Result<(), LinkError> {
    let body = encode(request)?;
    stream.write_u32(body.len() as u32).await?;
    stream.write_all(&body).await?;
    stream.flush().await?;
    Ok(())
}

pub(crate) async fn receive_plist(
    stream: &mut (impl AsyncRead + Unpin), remaining: &mut usize,
) -> Result<Dictionary, LinkError> {
    if *remaining < 4 { return Err(LinkError::InvalidResponse); }
    let size = stream.read_u32().await? as usize;
    *remaining -= 4;
    *remaining = remaining.checked_sub(size).ok_or(LinkError::InvalidResponse)?;
    decode(stream, size).await
}

pub(crate) struct Lockdown {
    stream: TlsStream<TcpStream>,
    session_id: String,
    mux: UsbMux,
    target: UsbDevice,
    tls: TlsConnector,
}

impl Lockdown {
    pub(crate) async fn properties(&mut self, domain: Option<&str>) -> Result<Dictionary, LinkError> {
        let mut request = Dictionary::new();
        if let Some(domain) = domain {
            request.insert("Domain".into(), domain.into());
        }
        let mut response = lockdown_request(&mut self.stream, "GetValue", request).await?;
        match response.remove("Value") {
            Some(Value::Dictionary(values)) => Ok(values),
            _ => Err(LinkError::InvalidResponse),
        }
    }

    async fn value(&mut self, key: &str, domain: Option<&str>) -> Result<Option<Value>, LinkError> {
        let mut request = fields([("Key", key.into())]);
        if let Some(domain) = domain {
            request.insert("Domain".into(), domain.into());
        }
        let mut response = lockdown_request(&mut self.stream, "GetValue", request).await?;
        Ok(response.remove("Value"))
    }

    pub(crate) async fn text(&mut self, key: &str) -> Option<String> {
        let Some(Value::String(text)) = self.value(key, None).await.ok().flatten() else {
            return None;
        };
        let text = text.trim();
        (!text.is_empty() && text.len() <= 128 && !text.chars().any(char::is_control))
            .then(|| text.to_owned())
    }

    pub(crate) async fn battery(&mut self) -> Option<u8> {
        self.value("BatteryCurrentCapacity", Some(BATTERY_DOMAIN)).await.ok().flatten()
            .and_then(|value| value.as_unsigned_integer())
            .filter(|capacity| *capacity <= 100)
            .map(|capacity| capacity as u8)
    }

    pub(crate) async fn will_encrypt(&mut self) -> Result<Option<bool>, LinkError> {
        Ok(self.value("WillEncrypt", Some(BACKUP_DOMAIN)).await?
            .and_then(|value| value.as_boolean()))
    }

    pub(crate) async fn service(&mut self, name: &'static str) -> Result<DeviceLink, LinkError> {
        let response = lockdown_request(&mut self.stream, "StartService", fields([("Service", name.into())])).await?;
        let port = response.get("Port").and_then(Value::as_unsigned_integer)
            .and_then(|value| u16::try_from(value).ok()).filter(|value| *value != 0)
            .ok_or(LinkError::InvalidResponse)?;
        let stream = self.mux.tunnel(&self.target, port).await?;
        if response.get("EnableServiceSSL").and_then(Value::as_boolean) == Some(true) {
            Ok(Box::new(self.tls.connect(server_name(), stream).await?))
        } else {
            Ok(Box::new(stream))
        }
    }

    pub(crate) async fn close(mut self) {
        let _ = lockdown_request(&mut self.stream, "StopSession", fields([
            ("SessionID", self.session_id.as_str().into()),
        ])).await;
    }
}

#[derive(Debug)]
struct PairedCertificate {
    certificate: CertificateDer<'static>,
    algorithms: WebPkiSupportedAlgorithms,
}

impl ServerCertVerifier for PairedCertificate {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        if end_entity != &self.certificate {
            return Err(rustls::Error::InvalidCertificate(CertificateError::UnknownIssuer));
        }
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(&self, message: &[u8], cert: &CertificateDer<'_>, signature: &DigitallySignedStruct)
        -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls12_signature(message, cert, signature, &self.algorithms)
    }

    fn verify_tls13_signature(&self, message: &[u8], cert: &CertificateDer<'_>, signature: &DigitallySignedStruct)
        -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature(message, cert, signature, &self.algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.algorithms.supported_schemes()
    }
}

fn certificate(bytes: &[u8]) -> Result<CertificateDer<'static>, LinkError> {
    if bytes.starts_with(b"-----BEGIN") {
        CertificateDer::from_pem_slice(bytes).map_err(|_| LinkError::InvalidResponse)
    } else if bytes.first() == Some(&0x30) {
        Ok(CertificateDer::from(bytes.to_vec()))
    } else {
        Err(LinkError::InvalidResponse)
    }
}

fn paired_tls(pair: &PairRecord) -> Result<TlsConnector, LinkError> {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let verifier = PairedCertificate {
        certificate: certificate(&pair.device_certificate)?,
        algorithms: provider.signature_verification_algorithms,
    };
    let key = if pair.host_private_key.starts_with(b"-----BEGIN") {
        PrivateKeyDer::from_pem_slice(&pair.host_private_key).map_err(|_| LinkError::InvalidResponse)?
    } else {
        PrivateKeyDer::try_from(pair.host_private_key.to_vec()).map_err(|_| LinkError::InvalidResponse)?
    };
    let mut config = ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|_| LinkError::Unavailable)?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(verifier))
        .with_client_auth_cert(vec![certificate(&pair.host_certificate)?], key)
        .map_err(|_| LinkError::InvalidResponse)?;
    config.enable_sni = false;
    Ok(TlsConnector::from(Arc::new(config)))
}

fn server_name() -> ServerName<'static> {
    ServerName::try_from("device").expect("fixed TLS server name")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn enumerates_usb_from_a_local_mux_fixture_and_skips_network_devices() {
        let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let address = listener.local_addr().unwrap();
        let fixture = tokio::spawn(async move {
            let (mut peer, _) = listener.accept().await.unwrap();
            let len = peer.read_u32_le().await.unwrap();
            assert_eq!(peer.read_u32_le().await.unwrap(), 1);
            assert_eq!(peer.read_u32_le().await.unwrap(), 8);
            assert_eq!(peer.read_u32_le().await.unwrap(), 1);
            let request = decode(&mut peer, len as usize - 16).await.unwrap();
            assert_eq!(request.get("MessageType").and_then(Value::as_string), Some("ListDevices"));
            let entries = ["USB", "Network"].into_iter().enumerate().map(|(index, kind)| {
                Value::Dictionary(fields([
                    ("DeviceID", ((index + 1) as u64).into()),
                    ("Properties", Value::Dictionary(fields([
                        ("SerialNumber", "00000000-0011223344556677".into()),
                        ("ConnectionType", kind.into()),
                    ]))),
                ]))
            }).collect();
            let body = encode(&fields([("DeviceList", Value::Array(entries))])).unwrap();
            for field in [16 + body.len() as u32, 1, 8, 1] {
                peer.write_u32_le(field).await.unwrap();
            }
            peer.write_all(&body).await.unwrap();
        });
        let mux = UsbMux { address, allow_system_record: false };
        let devices = tokio::time::timeout(DISCOVERY_TIMEOUT, mux.devices()).await.unwrap().unwrap();
        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0].mux_id, 1);
        fixture.await.unwrap();
    }
}
