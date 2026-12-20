//! The CLI and the connected plan both describe Codex service tiers.

use serde::Deserialize as _;

use super::{ModelOffer, ServiceTier, Speed, SpeedInfo};

impl ServiceTier {
    /// An unfamiliar tier must not take the model, or the rest of the catalog, out of the picker.
    pub fn read_codex<'de, D: serde::Deserializer<'de>>(reader: D) -> Result<Vec<Self>, D::Error> {
        let serde_json::Value::Array(rows) = serde_json::Value::deserialize(reader)? else {
            return Ok(Vec::new());
        };
        Ok(rows.into_iter().filter_map(|row| serde_json::from_value(row).ok()).collect())
    }
}

impl ModelOffer {
    /// Both discovery paths use the same mapping from Codex's service tiers. The order of the
    /// received list says nothing about speed. Unranked IDs remain directly selectable.
    #[must_use]
    pub fn with_codex_tiers(mut self, tiers: Vec<ServiceTier>) -> Self {
        let mut labels = Vec::new();
        for tier in tiers {
            if !tier.name.trim().is_empty() && tier.id.id().is_some() && !self.offers_speed(&tier.id) {
                self.speeds.push(tier.id.clone());
                labels.push(tier);
            }
        }
        if !labels.is_empty() {
            let order = vec![Speed::Standard, Speed::from("priority".to_owned()), Speed::from("ultrafast".to_owned())];
            self.speed_info = Some(SpeedInfo { labels, order });
        }
        self
    }
}
