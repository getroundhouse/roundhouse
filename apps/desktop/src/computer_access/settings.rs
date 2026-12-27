use protocol::computer::AccessId;
use protocol::model::HubKey;
use serde::{Deserialize, Deserializer, Serialize};

/// A hub allowed to request commands on this computer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct AllowedHub {
    /// `None` identifies the local hub.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    hub: Option<HubKey>,
    /// Made anew each time it's turned on, so nothing allowed before counts again.
    access: AccessId,
}

/// The hubs that are on. Every other starts off.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub(crate) struct AllowedHubs(Vec<AllowedHub>);

impl AllowedHubs {
    pub(crate) fn access(&self, hub: Option<&HubKey>) -> Option<&AccessId> {
        self.0.iter().find(|allowed| allowed.hub.as_ref() == hub).map(|allowed| &allowed.access)
    }

    /// `None` turns it off.
    pub(super) fn set(&mut self, hub: Option<&HubKey>, access: Option<AccessId>) {
        self.0.retain(|allowed| allowed.hub.as_ref() != hub);
        self.0.extend(access.map(|access| AllowedHub { hub: hub.cloned(), access }));
    }
}

/// One that can't be read is off, and no other setting is lost with it.
impl<'de> Deserialize<'de> for AllowedHubs {
    fn deserialize<D: Deserializer<'de>>(reader: D) -> Result<Self, D::Error> {
        let saved = serde_json::Value::deserialize(reader)?;
        let each = saved.as_array().into_iter().flatten();
        Ok(Self(each.filter_map(|allowed| AllowedHub::deserialize(allowed).ok()).collect()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_hub_is_off_until_its_turned_on_and_what_cant_be_read_is_off() {
        let studio = HubKey::from("ab".repeat(32));
        let mut allowed = AllowedHubs::default();
        assert_eq!((allowed.access(None), allowed.access(Some(&studio))), (None, None));

        allowed.set(Some(&studio), Some("first".into()));
        allowed.set(Some(&studio), Some("second".into()));
        let mut saved = serde_json::to_value(&allowed).unwrap();
        saved.as_array_mut().unwrap().push(serde_json::json!({"hub":7,"access":"third"}));
        let mut read: AllowedHubs = serde_json::from_value(saved).unwrap();

        assert_eq!(read, allowed);
        assert_eq!((read.access(None), read.access(Some(&studio))), (None, Some(&"second".into())));
        read.set(Some(&studio), None);
        assert_eq!(read, AllowedHubs::default());
        assert_eq!(serde_json::from_str::<AllowedHubs>(r#""on""#).unwrap(), AllowedHubs::default());
    }
}
