use super::{PORT, lock};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use rcgen::{CertificateParams, KeyPair, PKCS_ED25519};
use rustls::{ServerConfig, pki_types::PrivatePkcs8KeyDer};
use std::io;
use std::net::IpAddr;
use std::path::Path;
use std::sync::{Arc, Mutex};

/// The authenticated models session hands out the public certificate. Ed25519 gives
/// the same certificate for the same address after a restart.
fn certificate(data: &Path, ip: IpAddr) -> io::Result<(rcgen::Certificate, KeyPair)> {
    static GENERATING: Mutex<()> = Mutex::new(());
    let _guard = lock(&GENERATING);
    let path = data.join("config/share-tls.pk8");
    let key = match std::fs::read(&path) {
        Ok(bytes) => KeyPair::try_from(bytes.as_slice()).map_err(io::Error::other)?,
        Err(err) if err.kind() == io::ErrorKind::NotFound => {
            std::fs::create_dir_all(data.join("config"))?;
            let key = KeyPair::generate_for(&PKCS_ED25519).map_err(io::Error::other)?;
            hushpen_store::atomic::write_private(&path, &key.serialize_der(), 0o600)
                .map_err(io::Error::other)?;
            key
        }
        Err(err) => return Err(err),
    };
    let cert = CertificateParams::new(vec![ip.to_string()])
        .and_then(|params| params.self_signed(&key))
        .map_err(io::Error::other)?;
    Ok((cert, key))
}

pub(super) fn address(data: &Path, ip: IpAddr) -> io::Result<String> {
    let (cert, _) = certificate(data, ip)?;
    let pin = URL_SAFE_NO_PAD.encode(cert.der());
    Ok(format!("https://{ip}:{PORT}/hushpen-tls/{pin}/v1"))
}

pub(super) fn server(data: &Path, ip: IpAddr) -> io::Result<Arc<ServerConfig>> {
    let (cert, key) = certificate(data, ip)?;
    let key = PrivatePkcs8KeyDer::from(key.serialize_der());
    ServerConfig::builder()
        .with_no_client_auth()
        .with_single_cert(vec![cert.der().clone()], key.into())
        .map(Arc::new)
        .map_err(io::Error::other)
}
