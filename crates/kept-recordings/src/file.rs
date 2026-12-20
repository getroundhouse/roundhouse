use hint_words::{HintWord, PickedFrom};
use serde::{Deserialize, Serialize};

pub const AUDIO: &str = "audio.wav";

pub const FILE: &str = "recording.json";

/// The form this build writes. A later build reads an earlier one's.
pub const VERSION: u32 = 3;

/// Written as the dictation starts, and again as it ends.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Kept {
    pub version: u32,
    pub id: String,
    /// Since the Unix epoch.
    pub started_at_ms: u64,
    pub build: String,
    pub model: String,
    /// By its code, or `auto`.
    pub language: String,
    pub hint_boost: f32,
    pub hints: Vec<HintWord>,
    /// `None` if version 1 wrote it.
    pub picked_from: Option<PickedFrom>,
    pub field: Field,
    /// `None` when it was for one not made yet.
    pub workspace: Option<String>,
    pub chat: Option<String>,
    pub said_out_loud: bool,
    /// `None` until the microphone opened.
    pub device: Option<Device>,
    pub said: Vec<Said>,
    /// From its start, when it was stopped with its last words still to come.
    pub stopped_ms: Option<u64>,
    /// `None` if the app went before it ended.
    pub ended: Option<Ended>,
    /// By name, when it was another app's field and the system said which.
    pub app: Option<String>,
    /// Stands in for what's sent from a field in Roundhouse. `None` if nothing went in.
    pub inserted: Option<Inserted>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Inserted {
    pub text: String,
    pub by: InsertedBy,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum InsertedBy {
    Accessibility,
    Pasting,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum Field {
    Composer,
    NewWorkspace,
    QueuedPrompt,
    DiffComment,
    Answer,
    ProposalNote,
    ProposalAnswer,
    OtherApp,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Device {
    pub name: Option<String>,
    pub sample_rate: u32,
    pub channels: u16,
}

/// Something written of it, and when, from its start.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Said {
    pub at_ms: u64,
    pub text: Text,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Text {
    /// All that's been heard since the last sentence turned final.
    Live(String),
    /// One sentence's final text, or part of a long one's.
    Final(String),
}

/// How it ended, and when, from its start.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Ended {
    pub at_ms: u64,
    pub how: How,
    pub error: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum How {
    Heard,
    NothingHeard,
    Cancelled,
    /// Its field was hidden, or reused for something else, or another field dictated.
    FieldGone,
    Failed,
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::{Field, InsertedBy, Kept};

    #[test]
    fn version_1_is_read() {
        let kept: Kept = serde_json::from_value(version_1()).unwrap();
        assert_eq!((kept.picked_from.as_ref(), kept.app.as_ref(), kept.inserted.as_ref()), (None, None, None));
        assert_eq!(
            without(serde_json::to_value(&kept).unwrap(), &["picked_from", "app", "inserted"]),
            version_1(),
            "the rest is as it was written"
        );
    }

    #[test]
    fn version_2_is_read() {
        let kept: Kept = serde_json::from_value(version_2()).unwrap();
        assert_eq!((kept.app.as_ref(), kept.inserted.as_ref()), (None, None));
        assert_eq!(without(serde_json::to_value(&kept).unwrap(), &["app", "inserted"]), version_2());
    }

    #[test]
    fn version_3_is_read() {
        let written = version_3();
        let kept: Kept = serde_json::from_value(written.clone()).unwrap();
        assert_eq!((kept.field, kept.app.as_deref()), (Field::OtherApp, Some("TextEdit")));
        assert_eq!(kept.inserted.as_ref().map(|inserted| inserted.by), Some(InsertedBy::Pasting));
        assert_eq!(serde_json::to_value(&kept).unwrap(), written);
    }

    fn version_1() -> Value {
        json!({
            "version": 1, "id": "r1", "started_at_ms": 1_795_600_000_000_u64, "build": "0.1.500", "model": "bd13ddde",
            "language": "en", "hint_boost": 2.0, "hints": [{"text": "sqlite-vec", "spelled": true}],
            "field": "composer", "workspace": "w1", "chat": "s1", "said_out_loud": false,
            "device": {"name": "MacBook Pro Microphone", "sample_rate": 48000, "channels": 1},
            "said": [{"at_ms": 900, "text": {"live": "fix the"}}, {"at_ms": 1800, "text": {"final": "Fix the test."}}],
            "stopped_ms": 1500, "ended": {"at_ms": 1900, "how": "heard", "error": null}
        })
    }

    fn version_2() -> Value {
        let asked = json!({
            "header": "Pooling", "text": "Keep idle links?",
            "options": [{"label": "Keep them", "description": "Uses `idle_ms`."}, {"label": "Drop", "description": null}]
        });
        let mut written = version_1();
        written["version"] = json!(2);
        written["picked_from"] = json!({
            "typed": "Ask about", "attached": ["notes.md"], "open_file": "src/relay.rs", "question": asked,
            "proposal": {"title": "Holding links", "questions": [asked], "markdown": ["`LinkKeeper` drops it."]},
            "comment_on": "src/tunnel.rs", "repos": ["signalbox"],
            "workspace": {
                "name": "Bindery", "branches": ["anselm/bindery"], "repo": "signalbox", "commented": ["src/relay.rs"],
                "pull_request": "Keep the relay up"
            },
            "changed": ["src/relay.rs"], "chat": [{"first": 1, "last": 200}, {"first": 301, "last": 412}]
        });
        written
    }

    fn version_3() -> Value {
        let mut written = version_2();
        written["version"] = json!(3);
        written["field"] = json!("other_app");
        written["app"] = json!("TextEdit");
        written["inserted"] = json!({"text": "Fix the test.", "by": "pasting"});
        written
    }

    fn without(mut written: Value, added: &[&str]) -> Value {
        for field in added {
            written.as_object_mut().unwrap().remove(*field);
        }
        written
    }
}
