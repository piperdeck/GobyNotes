//! Android only: the certificate verifier (`rustls-platform-verifier`) asks Android's own trust store, through JNI, so it
//! needs the app's context before the first connection. The app calls `Tls.init(context)` at startup
//! (apps/android `sync/Tls.kt`), having loaded this library with `System.loadLibrary` so the JNI function is found.

use jni::JNIEnv;
use jni::objects::{JClass, JObject};

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_stickler_android_sync_Tls_init(mut env: JNIEnv, _class: JClass, context: JObject) {
    if let Err(e) = rustls_platform_verifier::android::init_with_env(&mut env, context) {
        eprintln!("Stickler: the certificate verifier couldn't start: {e}");
    }
}

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{CertificateError, DigitallySignedStruct, Error, SignatureScheme};

/// The platform verifier, except that a certificate with no OCSP responder isn't taken as revoked. Android's revocation
/// check is meant to be best-effort, but it fails outright on such a certificate ("Certificate does not specify OCSP
/// responder"), and Let's Encrypt's have had none since 2025. Android has already trusted the chain by then (otherwise
/// it says so), so only the host name, which the platform verifier checks last, is left to check.
/// shortcut: such a certificate's revocation isn't checked (Android's checker won't fetch its CRL), as Android's own HTTPS
/// checks no certificate's; drop this once rustls-platform-verifier soft-fails it, or check the CRL if that matters.
#[derive(Debug)]
pub(crate) struct Verifier(pub rustls_platform_verifier::Verifier);

impl ServerCertVerifier for Verifier {
    fn verify_server_cert(&self, end_entity: &CertificateDer<'_>, intermediates: &[CertificateDer<'_>], server_name: &ServerName<'_>,
                          ocsp: &[u8], now: UnixTime) -> Result<ServerCertVerified, Error> {
        match self.0.verify_server_cert(end_entity, intermediates, server_name, ocsp, now) {
            Err(Error::InvalidCertificate(CertificateError::Revoked)) if !crate::api::names_ocsp_responder(end_entity) => {
                rustls::client::verify_server_name(&rustls::server::ParsedCertificate::try_from(end_entity)?, server_name)?;
                Ok(ServerCertVerified::assertion())
            }
            other => other,
        }
    }
    fn verify_tls12_signature(&self, m: &[u8], c: &CertificateDer<'_>, d: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, Error> {
        self.0.verify_tls12_signature(m, c, d)
    }
    fn verify_tls13_signature(&self, m: &[u8], c: &CertificateDer<'_>, d: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, Error> {
        self.0.verify_tls13_signature(m, c, d)
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> { self.0.supported_verify_schemes() }
}
