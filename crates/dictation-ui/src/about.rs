use dictation::{Hint, Hints};
use hint_words::{Picked, PickedFrom};

/// Nothing here reads where it is or what the words were picked from, which go to whatever keeps the recording.
#[derive(Clone, Debug, Default)]
pub struct About {
    pub hints: Hints,
    pub picked_from: PickedFrom,
    pub within: Within,
    /// When it's another app's field and the system says.
    pub app: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Within {
    /// `None` for one not made yet.
    pub workspace: Option<String>,
    pub chat: Option<String>,
    /// Whether what's dictated is said in conversation mode, or what's sent was.
    pub said_out_loud: bool,
}

impl About {
    pub fn new(within: Within, Picked { words, from }: Picked) -> Self {
        let hints = Hints::new(words.into_iter().map(|word| Hint { text: word.text, spelled: word.spelled }));
        Self { hints, picked_from: from, within, app: None }
    }
}
