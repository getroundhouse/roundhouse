use serde::{Deserialize, Serialize};

/// What the certificate function answers a hub.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "answer", rename_all = "snake_case")]
pub enum Answer {
    /// The address is as the hub asked.
    Done {
        /// The certificate and those that vouch for it, in PEM, when the hub asked for one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        certificate: Option<String>,
    },
    /// The certificate isn't ready. The hub asks again after this long, with the same certificate request.
    NotYet {
        ask_again_s: u64,
    },
    Refused {
        why: Refusal,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Refusal {
    /// It isn't a request this version of the function reads.
    Unreadable,
    /// The name's key or the iroh key didn't sign it.
    NotSigned,
    /// The hub's clock and the function's are too far apart.
    Clock,
    /// The hub has sent a request since this one.
    Replayed,
    /// Roundhouse has blocked the hub.
    Blocked,
    /// Too many new hubs have asked from the same network today.
    TooManyNewHubs,
    /// Let's Encrypt gives no more certificates for new hubs for now.
    NoMoreCertificates,
    /// Let's Encrypt refused the certificate request, such as for a name that isn't the hub's.
    CertificateRequest,
    /// A reason newer than this build.
    #[serde(other)]
    Unknown,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_hub_reads_a_refusal_newer_than_itself() {
        let answer: Answer = serde_json::from_value(json!({"answer": "refused", "why": "solar_flare"})).unwrap();

        assert_eq!(answer, Answer::Refused { why: Refusal::Unknown });
    }
}
