use iroh_base::EndpointId;

use crate::HubName;

/// The name of the TXT record that has the hub's iroh key, which can change while the hub's name stays.
pub fn record_name(hub: HubName, domain: &str) -> String {
    format!("_roundhouse.{hub}.{domain}")
}

/// The iroh key in the text of a hub's record, `iroh=<key>`.
pub fn iroh_key(text: &str) -> Option<EndpointId> {
    text.strip_prefix("iroh=")?.parse().ok()
}

#[cfg(test)]
mod tests {
    use iroh_base::SecretKey;

    use super::*;

    #[test]
    fn a_record_gives_the_hubs_iroh_key() {
        let key = SecretKey::from_bytes(&[7; 32]).public();

        assert_eq!(iroh_key(&format!("iroh={key}")), Some(key));

        for other in ["", "iroh=", "iroh=hub", &key.to_string(), &format!("relay={key}")] {
            assert_eq!(iroh_key(other), None, "{other}");
        }
    }
}
