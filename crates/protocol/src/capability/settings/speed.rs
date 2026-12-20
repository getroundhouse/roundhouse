use serde::{Deserialize, Serialize};

use super::ModelOffer;

/// The first three names predate agent-defined service tiers. Preserve their stored and wire forms.
#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case", from = "String")]
pub enum Speed {
    #[default]
    #[n(1)]
    Standard,
    #[n(2)]
    Fast,
    #[n(3)]
    Flex,
    #[n(4)]
    Unknown,
    #[serde(untagged)]
    #[n(5)]
    Named(#[n(1)] SpeedId),
}

#[rrpc::message(transparent)]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
pub struct SpeedId(String);

fn valid_id(id: &str) -> bool {
    !matches!(id, "" | "unknown" | "default" | "standard" | "fast" | "flex") && id.bytes().all(|b| b.is_ascii_graphic())
}

impl From<String> for Speed {
    fn from(id: String) -> Self {
        match id.as_str() {
            "standard" => Self::Standard,
            "fast" => Self::Fast,
            "flex" => Self::Flex,
            _ if valid_id(&id) => Self::Named(SpeedId(id)),
            _ => Self::Unknown,
        }
    }
}

impl Speed {
    pub fn id(&self) -> Option<&str> {
        match self {
            Self::Standard => Some("standard"),
            Self::Fast => Some("fast"),
            Self::Flex => Some("flex"),
            Self::Named(id) if valid_id(&id.0) => Some(&id.0),
            Self::Named(_) | Self::Unknown => None,
        }
    }

    pub fn is_standard(&self) -> bool {
        *self == Self::Standard
    }
}

/// The ID sent to an agent and the label it supplies for the picker.
#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ServiceTier {
    #[n(1)]
    pub id: Speed,
    #[n(2)]
    pub name: String,
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct SpeedInfo {
    #[n(1)]
    pub labels: Vec<ServiceTier>,
    /// Slowest first, including known tiers currently unavailable to this account.
    #[n(2)]
    pub order: Vec<Speed>,
}

impl ModelOffer {
    pub fn offers_speed(&self, speed: &Speed) -> bool {
        speed.is_standard() || (speed.id().is_some() && self.speeds.contains(speed))
    }

    pub fn preferred_speed(&self, preferred: &Speed) -> Speed {
        if self.offers_speed(preferred) {
            return preferred.clone();
        }
        let Some(info) = &self.speed_info else { return Speed::Standard };
        let Some(at) = info.order.iter().position(|id| id == preferred) else { return Speed::Standard };
        info.order[..at].iter().rev().find(|id| self.offers_speed(id)).cloned().unwrap_or_default()
    }
}
