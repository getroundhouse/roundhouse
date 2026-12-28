use iroh_base::{EndpointId, SecretKey, Signature};
use serde::{Deserialize, Serialize};

use crate::{NameKey, NameKeyFailed, PublicNameKey, Refusal, base64_text};

/// How far a hub's clock can be from the function's. A request from further ahead would have the function refuse the
/// hub's later ones as replays once its clock was right.
pub const CLOCKS_APART_MS: u64 = 5 * 60 * 1000;

/// Signed along with each request, so neither key's signature means anything else.
const SIGNED_FOR: &[u8] = b"roundhouse certificate function v1\0";

/// How a hub wants its public address to be. Each says all of it, so sending one again changes nothing more.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AddressRequest {
    pub name_key: PublicNameKey,
    /// What the gateway dials the hub by.
    pub iroh_key: EndpointId,
    pub sent_at_ms: u64,
    pub address: Address,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Address {
    On {
        /// Set when the hub needs a certificate. The same request gets the same certificate, so the hub makes another
        /// for each renewal.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        certificate_request: Option<CertificateRequest>,
    },
    Off,
}

/// A PKCS#10 request in DER, for [`HubName::hostnames`](crate::HubName::hostnames).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct CertificateRequest(#[serde(with = "base64_text")] pub Vec<u8>);

/// An [`AddressRequest`] as a hub sends it, signed by both its keys. The name's key shows it's that hub's address, and
/// the iroh key that the address leads to the same hub.
///
/// A hub waits for each answer before it asks again. The function refuses a request older than the last it took, but
/// two it runs at once can finish in either order.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SignedRequest {
    /// The request's JSON, as text since it's these bytes that are signed.
    request: String,
    #[serde(with = "base64_text")]
    name_signature: Vec<u8>,
    #[serde(with = "base64_text")]
    iroh_signature: Vec<u8>,
}

#[derive(thiserror::Error, Debug)]
pub enum SigningFailed {
    #[error(transparent)]
    Key(#[from] NameKeyFailed),
    #[error("writing the request")]
    Json(#[from] serde_json::Error),
}

impl SignedRequest {
    pub fn new(address: Address, now_ms: u64, name: &NameKey, iroh: &SecretKey) -> Result<Self, SigningFailed> {
        let request = AddressRequest { name_key: name.public(), iroh_key: iroh.public(), sent_at_ms: now_ms, address };
        let request = serde_json::to_string(&request)?;
        let signed = signed_bytes(&request);
        Ok(Self {
            name_signature: name.sign(&signed)?,
            iroh_signature: iroh.sign(&signed).to_bytes().to_vec(),
            request,
        })
    }

    /// The request, once both keys it names are known to have signed it, at about this time.
    pub fn check(&self, now_ms: u64) -> Result<AddressRequest, Refusal> {
        let request: AddressRequest = serde_json::from_str(&self.request).map_err(|_| Refusal::Unreadable)?;
        let signed = signed_bytes(&self.request);
        let iroh_signature = Signature::try_from(self.iroh_signature.as_slice()).map_err(|_| Refusal::NotSigned)?;
        if !request.name_key.signed(&signed, &self.name_signature)
            || request.iroh_key.verify(&signed, &iroh_signature).is_err()
        {
            return Err(Refusal::NotSigned);
        }
        if request.sent_at_ms.abs_diff(now_ms) > CLOCKS_APART_MS {
            return Err(Refusal::Clock);
        }
        Ok(request)
    }
}

fn signed_bytes(request: &str) -> Vec<u8> {
    [SIGNED_FOR, request.as_bytes()].concat()
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_800_000_000_000;

    fn name_key(seed: u8) -> NameKey {
        NameKey::from_seed(&[seed; 32]).unwrap()
    }

    fn iroh_key(seed: u8) -> SecretKey {
        SecretKey::from_bytes(&[seed; 32])
    }

    fn on() -> Address {
        Address::On { certificate_request: Some(CertificateRequest(vec![1, 2, 3])) }
    }

    /// As the function gets it.
    fn sent(request: &SignedRequest) -> SignedRequest {
        serde_json::from_str(&serde_json::to_string(request).unwrap()).unwrap()
    }

    #[test]
    fn a_request_signed_by_both_keys_gives_the_hub_and_what_it_wants() {
        for address in [on(), Address::On { certificate_request: None }, Address::Off] {
            let signed = SignedRequest::new(address.clone(), NOW, &name_key(1), &iroh_key(2)).unwrap();

            let request = sent(&signed).check(NOW).unwrap();

            assert_eq!(request.name_key.hub(), name_key(1).public().hub());
            assert_eq!((request.iroh_key, request.address), (iroh_key(2).public(), address));
        }
    }

    #[test]
    fn a_request_either_key_didnt_sign_is_refused() {
        let ours = SignedRequest::new(on(), NOW, &name_key(1), &iroh_key(2)).unwrap();
        let another_name = SignedRequest::new(on(), NOW, &name_key(3), &iroh_key(2)).unwrap();
        let another_iroh = SignedRequest::new(on(), NOW, &name_key(1), &iroh_key(4)).unwrap();
        let later = SignedRequest::new(on(), NOW + 1, &name_key(1), &iroh_key(2)).unwrap();
        let unprefixed = SignedRequest {
            iroh_signature: iroh_key(2).sign(ours.request.as_bytes()).to_bytes().to_vec(),
            ..ours.clone()
        };

        for (forged, what) in [
            // Someone with only one of the keys a request names, who signs with another in place of the other.
            (SignedRequest { name_signature: ours.name_signature.clone(), ..another_name }, "another hub's name"),
            (SignedRequest { iroh_signature: ours.iroh_signature.clone(), ..another_iroh }, "another hub's iroh key"),
            (SignedRequest { request: later.request, ..ours.clone() }, "a request changed since"),
            (SignedRequest { name_signature: Vec::new(), ..ours.clone() }, "no name signature"),
            (SignedRequest { iroh_signature: Vec::new(), ..ours }, "no iroh signature"),
            (unprefixed, "a signature that wasn't for this"),
        ] {
            assert_eq!(forged.check(NOW), Err(Refusal::NotSigned), "{what}");
        }
    }

    #[test]
    fn a_request_is_only_good_for_a_few_minutes_either_way() {
        let signed = SignedRequest::new(Address::Off, NOW, &name_key(1), &iroh_key(2)).unwrap();

        for now in [NOW - CLOCKS_APART_MS, NOW + CLOCKS_APART_MS] {
            assert!(signed.check(now).is_ok());
        }
        for now in [NOW - CLOCKS_APART_MS - 1, NOW + CLOCKS_APART_MS + 1] {
            assert_eq!(signed.check(now), Err(Refusal::Clock));
        }
    }

    #[test]
    fn a_request_this_build_cant_read_is_refused() {
        let signed = SignedRequest::new(Address::Off, NOW, &name_key(1), &iroh_key(2)).unwrap();
        let newer = SignedRequest { request: signed.request.replace("\"off\"", "\"paused\""), ..signed };

        assert_eq!(newer.check(NOW), Err(Refusal::Unreadable));
    }
}
