use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Choice {
    On,
    /// For dictation, the composer has no microphone.
    Off,
    /// What uses it offers to turn it on, so nothing is downloaded without asking. A choice saved by a newer build
    /// reads as this, for the same reason.
    #[default]
    #[serde(other)]
    AskFirst,
}

impl Choice {
    /// In the order Settings lists them.
    pub const ALL: [Self; 3] = [Self::AskFirst, Self::On, Self::Off];

    pub fn label(self) -> &'static str {
        match self {
            Self::AskFirst => "Ask first",
            Self::On => "On",
            Self::Off => "Off",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Choice;

    #[test]
    fn its_kept_by_name_and_one_this_build_doesnt_know_asks_first() {
        let kept = |choice| serde_json::to_string(&choice).unwrap();
        assert_eq!(kept(Choice::AskFirst), r#""ask_first""#);
        assert_eq!(kept(Choice::Off), r#""off""#);
        let read = |text: &str| serde_json::from_str::<Choice>(text).unwrap();
        assert_eq!(read(r#""on""#), Choice::On);
        assert_eq!(read(r#""only_on_wednesdays""#), Choice::AskFirst);
    }
}
