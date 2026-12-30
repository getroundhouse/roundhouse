use hint_words::PickedFrom;
use protocol::capability::asking::{Choose, Question, QuestionOption, TypedAnswer};
use protocol::event::EventBody;
use protocol::fixtures;
use protocol::model::{
    OptionPlace, Place, ProposalOption, ProposalQuestion, Proposed, Recommendation, RevisionNumber, Seq,
};
use protocol::prompt::{Prompt, PromptFrom};

use super::context::{sample_log, sample_workspace, texts, workspace};
use crate::hints::{Around, Field, pick};
use crate::transcript_log::TranscriptLog;

#[test]
fn collects_jargon_and_proper_nouns_across_tool_heavy_turns_while_skipping_common_english() {
    let in_ws = sample_workspace();
    let log = sample_log();
    let question = Question {
        text: "Should `WorkspacePane` use SQLite or Postgres?".into(),
        header: Some("Database".into()),
        options: vec![
            QuestionOption {
                label: "Postgres".into(),
                description: Some("Uses `sqlx`.".into()),
                recommended: true,
                preview: None,
            },
            QuestionOption { label: "Redis".into(), description: None, recommended: false, preview: None },
        ],
        choose: Choose::One,
        typed: TypedAnswer::Yes,
    };

    let around = Around { workspace: Some(workspace(&in_ws)), chat: Some(&log) };
    let hints = texts(Field::Answer { typed: "", question: &question, around }.picked().words);

    for expected in [
        "Database",
        "Postgres",
        "sqlx",
        "Redis",
        "WorkspacePane",
        "SQLite",
        "entrecampos",
        "dictation-hints",
        "roundhouse",
        "dictation",
        "Core ML",
        "Neural Engine",
        "cblas_sgemm",
        "Whisper",
    ] {
        assert!(hints.iter().any(|h| h == expected), "missing {expected:?} in {hints:?}");
    }
    for unwanted in ["src", "crates", "words", "hints", "MAX_HINTS", "Should", "Runs", "Recommended"] {
        assert!(!hints.iter().any(|h| h.eq_ignore_ascii_case(unwanted)), "unexpected {unwanted:?} in {hints:?}");
    }
}

#[test]
fn only_names_from_outside_the_workspace_are_spelled_as_hinted() {
    let in_ws = sample_workspace();

    let field = Field::Composer {
        typed: "Load `sqlite-vec` here, and keep `dictation-hints` apart.",
        attached: &[],
        open_file: Some("crates/stale-reports/src/due-dates.rs"),
        around: Around { workspace: Some(workspace(&in_ws)), chat: None },
    };
    let hints = field.picked().words;

    let spelled = |text: &str| hints.iter().find(|hint| hint.text == text).map(|hint| hint.spelled);
    for own in ["entrecampos", "roundhouse", "due-dates", "stale-reports"] {
        assert_eq!(spelled(own), Some(false), "{own:?} in {hints:?}");
    }
    for named in ["sqlite-vec", "dictation-hints"] {
        assert_eq!(spelled(named), Some(true), "{named:?} in {hints:?}");
    }
}

#[test]
fn a_prompt_the_hub_wrote_gives_no_hints() {
    let mut log = TranscriptLog::new(Place::default());
    let from = PromptFrom::ProposalResponse { by: None, proposal: "p".into(), revision: RevisionNumber::FIRST };
    let told = Prompt::new("I chose B, Kesslerbahn Platform, in your proposal \"Holding\" (p).");
    log.apply_event(fixtures::event(Seq::new(1), EventBody::UserPrompt { client_msg_id: None, prompt: told, from }));
    let said = Prompt::new("Ask Wollstonecraft about it.");
    let person = EventBody::UserPrompt { client_msg_id: None, prompt: said, from: PromptFrom::Person };
    log.apply_event(fixtures::event(Seq::new(2), person));

    let hints = texts(pick(&PickedFrom::default(), Some(&log)));

    assert!(hints.iter().any(|h| h == "Wollstonecraft"), "the person's words: {hints:?}");
    assert!(!hints.iter().any(|h| h.contains("Kesslerbahn")), "not the hub's: {hints:?}");
}

#[test]
fn a_proposal_gives_its_names_and_the_code_its_markdown_names() {
    let option = |label: &str, description: &str, body: &str| ProposalOption {
        label: label.into(),
        description: description.into(),
        body: body.into(),
        letter: None,
    };
    let proposed = Proposed {
        title: "Holding a train".into(),
        context: "Today `SignalBox` releases every train at once.".into(),
        questions: vec![ProposalQuestion {
            header: "Dwell".into(),
            text: "Where does the wait live?".into(),
            details: "| | Kesslerbahn | Wollstonecraft |\n|-|-|-|\n| Restart | kept | lost |".into(),
            options: vec![
                option("Kesslerbahn", "It counts down in `dwell_ms`.", "Keeps it in `signal_state`."),
                option("Wollstonecraft", "The train waits.", "Nothing new is stored."),
            ],
            recommended: Some(Recommendation { option: OptionPlace(0), why: "It survives `hub_restart`.".into() }),
        }],
    };

    let field = Field::ProposalNote { typed: None, proposal: &proposed, around: Around::default() };
    let hints = texts(field.picked().words);

    for expected in ["Dwell", "Kesslerbahn", "Wollstonecraft", "dwell_ms", "SignalBox", "signal_state", "hub_restart"] {
        assert!(hints.iter().any(|h| h == expected), "missing {expected:?} in {hints:?}");
    }
    for unwanted in ["Where", "train", "wait", "Nothing"] {
        assert!(!hints.iter().any(|h| h.eq_ignore_ascii_case(unwanted)), "unexpected {unwanted:?} in {hints:?}");
    }
}

#[test]
fn a_long_proposal_leaves_room_for_what_comes_after_it() {
    let identifiers: Vec<String> = (0..200).map(|n| format!("`zeta_{n}`")).collect();
    let proposed = Proposed {
        title: "Holding".into(),
        context: identifiers.join(" "),
        questions: vec![ProposalQuestion {
            header: "Dwell".into(),
            text: "Where?".into(),
            details: String::new(),
            options: vec![],
            recommended: None,
        }],
    };

    let shown = sample_workspace();
    let field = Field::ProposalNote {
        typed: None,
        proposal: &proposed,
        around: Around { workspace: Some(workspace(&shown)), chat: None },
    };
    let hints = texts(field.picked().words);

    assert!(hints.iter().any(|h| h == "entrecampos"), "room after it: {} hints", hints.len());
    assert!(hints.iter().filter(|h| h.starts_with("zeta_")).count() <= 40, "{hints:?}");
}

#[test]
fn prose_hints_a_lowercase_word_english_rarely_uses() {
    let typed = "we'll keep tokio for now, and the long-running jobs don't need kustomize or ingress-nginx, \
                 just a built-in timer and ntfy.sh";
    let hints = texts(pick(&PickedFrom { typed: typed.into(), ..PickedFrom::default() }, None));

    for expected in ["tokio", "kustomize", "ingress-nginx", "ntfy.sh"] {
        assert!(hints.iter().any(|h| h == expected), "missing {expected:?} in {hints:?}");
    }
    for unwanted in ["we'll", "keep", "jobs", "long-running", "don't", "built-in", "timer"] {
        assert!(!hints.iter().any(|h| h == unwanted), "unexpected {unwanted:?} in {hints:?}");
    }
}
