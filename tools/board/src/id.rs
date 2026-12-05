use std::fmt;
use std::str::FromStr;

/// What a board's element is called, unique on its board, so a note can be pinned to it and the element found again
/// after the board changes around it.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Id(String);

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
#[error("an ID is letters, digits, `-`, `_` and `.`, and `{0}` isn't")]
pub struct BadId(pub String);

impl Id {
    pub fn new(id: impl Into<String>) -> Result<Self, BadId> {
        let id = id.into();
        let fits = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.');
        if id.is_empty() || !id.chars().all(fits) {
            return Err(BadId(id));
        }
        Ok(Id(id))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl FromStr for Id {
    type Err = BadId;

    fn from_str(id: &str) -> Result<Self, BadId> {
        Id::new(id)
    }
}

impl fmt::Display for Id {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_id_is_a_name_without_spaces() {
        assert_eq!(Id::new("chip-kinds.row_2").map(|id| id.to_string()), Ok("chip-kinds.row_2".to_string()));

        for bad in ["", "two words", "a/b", "é"] {
            assert_eq!(Id::new(bad), Err(BadId(bad.to_string())), "{bad:?}");
        }
    }
}
