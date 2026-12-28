use public_address::{CertificateRequest, HubName, base64_text};
use rcgen::{CertificateParams, DistinguishedName, KeyPair, PKCS_ECDSA_P384_SHA384};
use rustls::crypto::aws_lc_rs;
use rustls::pki_types::pem::PemObject as _;
use rustls::pki_types::{CertificateDer, PrivatePkcs8KeyDer};
use rustls::sign::CertifiedKey;
use serde::{Deserialize, Serialize};
use x509_parser::parse_x509_certificate;

/// A certificate the hub is asking for. The same request always gets the same certificate, so the hub keeps this from
/// before it first asks until it has the certificate.
#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Order {
    /// The TLS key, in PKCS#8. It never leaves the hub.
    #[serde(with = "base64_text")]
    key: Vec<u8>,
    #[serde(with = "base64_text")]
    request: Vec<u8>,
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Certificate {
    #[serde(with = "base64_text")]
    key: Vec<u8>,
    /// In PEM, with the hub's own first.
    chain: String,
}

#[derive(thiserror::Error, Debug)]
pub(crate) enum BadCertificate {
    #[error("the certificate isn't PEM")]
    NotPem,
    #[error("the certificate has no dates")]
    NoDates,
    #[error(transparent)]
    Unusable(#[from] rustls::Error),
}

impl Order {
    /// For every service of `hub`.
    pub(crate) fn new(hub: HubName, domain: &str) -> Result<Self, rcgen::Error> {
        let key = KeyPair::generate_for(&PKCS_ECDSA_P384_SHA384)?;
        let mut params = CertificateParams::new([format!("*.{hub}.{domain}")])?;
        params.distinguished_name = DistinguishedName::new();
        let request = params.serialize_request(&key)?.der().to_vec();
        Ok(Self { key: key.serialize_der(), request })
    }

    pub(crate) fn request(&self) -> CertificateRequest {
        CertificateRequest(self.request.clone())
    }

    /// The certificate it got, once it's known to be for this key.
    pub(crate) fn filled(&self, chain: String) -> Result<Certificate, BadCertificate> {
        let certificate = Certificate { key: self.key.clone(), chain };
        certificate.renew_at_ms()?;
        certificate.certified()?;
        Ok(certificate)
    }
}

impl Certificate {
    pub(crate) fn certified(&self) -> Result<CertifiedKey, BadCertificate> {
        let key = PrivatePkcs8KeyDer::from(self.key.clone());
        Ok(CertifiedKey::from_der(self.chain()?, key.into(), &aws_lc_rs::default_provider())?)
    }

    /// Two thirds of the way through its life, as Let's Encrypt asks, which leaves weeks to retry in.
    pub(crate) fn renew_at_ms(&self) -> Result<i64, BadCertificate> {
        let chain = self.chain()?;
        let own = chain.first().ok_or(BadCertificate::NotPem)?;
        let (_, own) = parse_x509_certificate(own).map_err(|_| BadCertificate::NoDates)?;
        let (from, until) = (own.validity().not_before.timestamp(), own.validity().not_after.timestamp());
        Ok((from + (until - from) / 3 * 2) * 1000)
    }

    fn chain(&self) -> Result<Vec<CertificateDer<'static>>, BadCertificate> {
        CertificateDer::pem_slice_iter(self.chain.as_bytes())
            .collect::<Result<_, _>>()
            .map_err(|_| BadCertificate::NotPem)
    }
}
