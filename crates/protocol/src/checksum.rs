use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

/// A file's SHA-256. It's read from 64 hexadecimal digits in either case, and written in lowercase, as `sha256sum`
/// prints one, so it can be compared with what a machine works out without minding how a release wrote it.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(try_from = "String", into = "String")]
pub struct Sha256([u8; 32]);

#[derive(thiserror::Error, Clone, Debug, PartialEq, Eq)]
#[error("{0:?} isn't a SHA-256, which is 64 hexadecimal digits")]
pub struct NotASha256(String);

impl Sha256 {
    pub fn bytes(self) -> [u8; 32] {
        self.0
    }
}

impl From<[u8; 32]> for Sha256 {
    fn from(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }
}

impl FromStr for Sha256 {
    type Err = NotASha256;

    fn from_str(hex: &str) -> Result<Self, NotASha256> {
        let bad = || NotASha256(hex.to_owned());
        // `from_str_radix` would take a sign too.
        if hex.len() != 64 || !hex.bytes().all(|digit| digit.is_ascii_hexdigit()) {
            return Err(bad());
        }
        let mut bytes = [0; 32];
        for (byte, pair) in bytes.iter_mut().zip(hex.as_bytes().as_chunks::<2>().0) {
            let pair = std::str::from_utf8(pair).map_err(|_| bad())?;
            *byte = u8::from_str_radix(pair, 16).map_err(|_| bad())?;
        }
        Ok(Self(bytes))
    }
}

impl TryFrom<String> for Sha256 {
    type Error = NotASha256;

    fn try_from(hex: String) -> Result<Self, NotASha256> {
        hex.parse()
    }
}

impl From<Sha256> for String {
    fn from(sha256: Sha256) -> Self {
        sha256.to_string()
    }
}

impl fmt::Display for Sha256 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.iter().try_for_each(|byte| write!(f, "{byte:02x}"))
    }
}

impl fmt::Debug for Sha256 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Sha256({self})")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const UPPER: &str = "3FE1C65FB99EE874651C5A87FA8354CC51E10D010A1DC262238309BD235BC5DF";

    #[test]
    fn it_reads_either_case_and_writes_lowercase() {
        let upper: Sha256 = UPPER.parse().unwrap();
        let lower: Sha256 = UPPER.to_lowercase().parse().unwrap();

        assert_eq!(upper, lower);
        assert_eq!(upper.to_string(), UPPER.to_lowercase());
        assert_eq!(serde_json::to_string(&upper).unwrap(), format!("\"{}\"", UPPER.to_lowercase()));
        assert_eq!(serde_json::from_str::<Sha256>(&format!("\"{UPPER}\"")).unwrap(), upper);
        assert_eq!(Sha256::from(upper.bytes()), upper);
    }

    #[test]
    fn it_refuses_anything_but_64_hexadecimal_digits() {
        let signed = format!("+{}", &UPPER[1..]);
        let spaced = format!("{} ", &UPPER[1..]);
        let quoted = format!("{}'; rm -rf /; '", &UPPER[..48]);
        for not in ["", "ab12", &UPPER[1..], &format!("{UPPER}0"), &signed, &spaced, &quoted, &UPPER.replace('3', "g")]
        {
            assert_eq!(not.parse::<Sha256>(), Err(NotASha256(not.to_owned())), "{not:?}");
            assert!(serde_json::from_value::<Sha256>(serde_json::Value::from(not)).is_err(), "{not:?}");
        }
    }
}
