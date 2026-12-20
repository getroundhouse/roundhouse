//! A pairing link admits the key proved by the joining device.

use serde::{Deserialize, Serialize};
use unicode_properties::{GeneralCategory, UnicodeGeneralCategory as _};

use crate::client::{ApiError, ErrorCode};
use crate::model::DeviceId;

/// Enough for any name a phone or computer gives itself.
pub const MAX_DEVICE_NAME_CHARS: usize = 100;

/// Trimmed. One with a control or format character is refused, since an escape sequence or a bidi override could
/// change what a terminal or a list shows, and a character with no width could make one name look like another.
pub fn device_name_from(name: &str) -> Result<&str, ApiError> {
    let name = name.trim();
    let invalid = |message: String| Err(ApiError::new(ErrorCode::InvalidRequest, message));
    if name.is_empty() || name.chars().count() > MAX_DEVICE_NAME_CHARS {
        return invalid(format!("a device's name has to be 1 to {MAX_DEVICE_NAME_CHARS} characters"));
    }
    if name.chars().any(|c| c.is_control() || c.general_category() == GeneralCategory::Format) {
        return invalid(format!("a device's name can't have control or format characters, as {name:?} does"));
    }
    Ok(name)
}

/// Makes `raw` a name [`device_name_from`] accepts, or `fallback` when nothing printable remains.
pub fn clean_device_name(raw: &str, fallback: &str) -> String {
    let filtered: String = raw
        .chars()
        .filter(|&c| !c.is_control() && c.general_category() != GeneralCategory::Format)
        .take(MAX_DEVICE_NAME_CHARS)
        .collect();
    let trimmed = filtered.trim();
    if trimmed.is_empty() { fallback.to_string() } else { trimmed.to_string() }
}

/// Declares secrets: text that's only compared and passed along, which `Debug` leaves out, so a request or
/// reply in a log can't give one away. They're plain strings on the wire.
macro_rules! secrets {
    ($($(#[$doc:meta])* $name:ident),+ $(,)?) => {$(
        $(#[$doc])*
        #[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Hash)]
        #[serde(transparent)]
        pub struct $name(String);

        impl $name {
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl std::fmt::Debug for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(concat!(stringify!($name), "(…)"))
            }
        }

        impl From<String> for $name {
            fn from(secret: String) -> Self {
                Self(secret)
            }
        }

        impl From<&str> for $name {
            fn from(secret: &str) -> Self {
                Self(secret.to_string())
            }
        }
    )+};
}

secrets!(
    /// Pairs one device, once, for a few minutes after the hub made it. The hub keeps it only in memory.
    PairingCode,
);

/// A paired device the hub still admits. Its ID is its authenticated key.
#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    #[n(1)]
    pub id: DeviceId,
    #[n(2)]
    pub name: String,
    #[n(3)]
    pub paired_at_ms: i64,
    /// When it last authenticated or disconnected.
    #[n(4)]
    pub last_seen_ms: i64,
    #[n(5)]
    pub connections: u32,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[expect(unreachable_pub, reason = "a secret's type is public, as the protocol's are, and this is a test's")]
    mod made_up {
        use super::*;

        secrets!(
            /// A secret made up for the test.
            MadeUpSecret,
        );
    }
    use made_up::MadeUpSecret;

    #[test]
    fn a_secret_stays_out_of_debug_output_and_reads_as_plain_text() {
        let secret = MadeUpSecret::from("s3cret");

        assert_eq!(format!("{secret:?}"), "MadeUpSecret(…)");
        assert_eq!(serde_json::to_string(&secret).unwrap(), "\"s3cret\"");
        assert_eq!(serde_json::from_str::<MadeUpSecret>("\"s3cret\"").unwrap(), secret);
        assert_eq!(secret.as_str(), "s3cret");
    }
}
