//! What a host says of its field: where it is, and what's dictated into it, as each recording starts.

use dictation::{Hint, Hints};
use hint_words::{Picked, PickedFrom};

/// What's dictated is about, to the field's host. Nothing here reads where it is or what the words were picked from,
/// which go to whatever keeps the recording.
#[derive(Clone, Debug, Default)]
pub struct About {
    /// The words to favour.
    pub hints: Hints,
    /// What they were picked from.
    pub picked_from: PickedFrom,
    pub within: Within,
    /// The app it's dictated into, by name, when it's another app's field and the system says.
    pub app: Option<String>,
}

/// Where a field is, to its host.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Within {
    /// The workspace it's in, by its ID, unless it's for one not made yet.
    pub workspace: Option<String>,
    /// The chat it's in, by its ID, if it's in one.
    pub chat: Option<String>,
    /// Whether what's dictated is said in conversation mode, or what's sent was.
    pub said_out_loud: bool,
}

impl About {
    /// What's dictated into a field `within` there is about, with the words `picked` for it.
    pub fn new(within: Within, Picked { words, from }: Picked) -> Self {
        let hints = Hints::new(words.into_iter().map(|word| Hint { text: word.text, spelled: word.spelled }));
        Self { hints, picked_from: from, within, app: None }
    }
}
