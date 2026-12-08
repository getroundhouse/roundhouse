use std::fmt;
use std::str::FromStr;

/// A version of Chrome, such as `158.0.8127.107`: its major, minor, build and patch numbers, compared in that order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Version([u32; 4]);

#[derive(Debug, thiserror::Error)]
#[error("{0:?} isn't a version of Chrome, which is four numbers between dots")]
pub struct NotAVersion(pub String);

impl Version {
    pub fn major(self) -> u32 {
        self.0[0]
    }
}

impl FromStr for Version {
    type Err = NotAVersion;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let wrong = || NotAVersion(text.to_string());
        let mut numbers = [0; 4];
        let mut parts = text.split('.');
        for number in &mut numbers {
            let part = parts.next().ok_or_else(wrong)?;
            if part.is_empty() || !part.bytes().all(|byte| byte.is_ascii_digit()) {
                return Err(wrong());
            }
            *number = part.parse().map_err(|_| wrong())?;
        }
        if parts.next().is_some() {
            return Err(wrong());
        }
        Ok(Self(numbers))
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [major, minor, build, patch] = self.0;
        write!(f, "{major}.{minor}.{build}.{patch}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_by_each_number_in_turn() {
        let ordered = ["9.0.0.0", "158.0.8127.9", "158.0.8127.107", "158.0.8128.0", "159.0.0.1"];

        let versions: Vec<Version> = ordered.iter().map(|text| text.parse().unwrap()).collect();

        assert!(versions.is_sorted(), "{versions:?}");
        assert_eq!(versions[2].to_string(), "158.0.8127.107");
        assert_eq!(versions[2].major(), 158);
    }

    #[test]
    fn what_isnt_four_numbers_isnt_a_version() {
        for text in
            ["", "158", "158.0.8127", "158.0.8127.107.1", "158.0.x.107", "158..8127.107", "-1.0.0.0", "1.0.0.+1"]
        {
            assert!(text.parse::<Version>().is_err(), "{text}");
        }
    }
}
