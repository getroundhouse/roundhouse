#![cfg(test)]

use std::path::Path;

use client_ui::recordings::{DELETE, STATUS};
use dictation::empty_model::MODEL;
use dictation::fake::FakeEngine;
use gpui_kit::TestAppContext;
use kept_recordings::{AUDIO, FILE, Field, HEADER_BYTES, How, Kept, SENT, Sent, Text};
use telemetry_sdk::testing::Logs;
use test_hub::TestHub;

use crate::support::Phone;
use crate::support::dictating::{SCRIPT, on_a_hub, ready, say, written};

fn keeping<'a>(cx: &'a mut TestAppContext, hub: &TestHub, engine: &FakeEngine) -> (Phone<'a>, tempfile::TempDir) {
    let (workspace, mut phone, dir) = on_a_hub(cx, hub, engine);
    phone.tap("settings");
    phone.tap(mobile::DICTATION);
    phone.choose("On");
    phone.wait("dictation ready", |phone| ready(phone));
    assert!(!phone.has(DELETE));
    phone.tap(mobile::KEEP_RECORDINGS);
    phone.tap("back");
    phone.open_chat(&workspace);
    (phone, dir)
}

fn recording(folder: &Path, logs: &Logs, how: How, samples: &[f32]) -> Kept {
    let events = logs.events();
    let started = events.iter().find(|event| event["event"] == "dictation.started").unwrap();
    let id = started["fields"]["recording_id"].as_str().unwrap();
    let at = folder.join(id);
    let kept: Kept = serde_json::from_slice(&std::fs::read(at.join(FILE)).unwrap()).unwrap();
    assert_eq!(kept.id, id);
    assert_eq!(kept.ended.as_ref().unwrap().how, how);
    let wav = std::fs::read(at.join(AUDIO)).unwrap();
    let (header, audio) = wav.split_at(HEADER_BYTES);
    assert_eq!(header, kept_recordings::header(dictation::SAMPLE_RATE, u32::try_from(audio.len()).unwrap()));
    let heard: Vec<_> = audio.as_chunks().0.iter().map(|sample| f32::from_le_bytes(*sample)).collect();
    assert_eq!(heard.len(), samples.len());
    assert_eq!(heard, samples);
    kept
}

#[gpui_kit::test]
fn a_dictated_prompt_can_be_replayed_and_what_was_sent_is_kept_once(cx: &mut TestAppContext) {
    let (hub, engine) = (TestHub::scripted(), FakeEngine::new(SCRIPT));
    let (mut phone, dir) = keeping(cx, &hub, &engine);
    let folder = dir.path().join("recordings");
    phone.type_into("composer", "Ask WombatService to ");
    let logs = Logs::capture();
    phone.tap(mobile::MICROPHONE);
    say(&phone, &engine, "fix the flaky test");
    phone.wait("a preview", |phone| phone.has(dictation_ui::LIVE_LINE));
    phone.tap("send");
    let mut prompts = Vec::new();
    phone.wait("the prompt", |phone| {
        prompts = phone.prompts();
        !prompts.is_empty()
    });
    written(&phone);

    let kept = recording(&folder, &logs, How::Heard, &engine.saying("fix the flaky test"));
    assert_eq!(kept.field, Field::Composer);
    assert_eq!(kept.model, MODEL.revision);
    assert!(!kept.build.is_empty());
    assert_eq!(kept.language, engine.last_language().code());
    assert_eq!(kept.picked_from.unwrap().typed, "Ask WombatService to ");
    assert_eq!(kept.chat, Some(phone.chat_shown().unwrap().to_string()));
    assert!(kept.stopped_ms.is_some());
    assert!(kept.said.iter().any(|said| matches!(said.text, Text::Live(_))));
    assert!(kept.said.iter().any(|said| matches!(said.text, Text::Final(_))));
    assert!(!logs.text().contains("WombatService"));
    assert!(!logs.text().contains("flaky"));
    drop(logs);
    let sent: Sent = serde_json::from_slice(&std::fs::read(folder.join(SENT)).unwrap()).unwrap();
    assert_eq!(prompts, [sent.text]);
    assert_eq!(sent.from.chat, kept.chat);
    phone.send("Only typed.");
    phone.wait("a second prompt", |phone| phone.prompts().len() == 2);
    written(&phone);
    assert_eq!(std::fs::read_to_string(folder.join(SENT)).unwrap().lines().count(), 1);
}

#[gpui_kit::test]
fn cancel_and_no_recognition_keep_the_input_and_deletion_needs_confirmation(cx: &mut TestAppContext) {
    let (hub, engine) = (TestHub::new(), FakeEngine::new(SCRIPT));
    let (mut phone, dir) = keeping(cx, &hub, &engine);
    let folder = dir.path().join("recordings");
    let logs = Logs::capture();
    phone.tap(mobile::MICROPHONE);
    say(&phone, &engine, "fix the test");
    phone.tap(dictation_ui::CANCEL);
    written(&phone);
    let cancelled = recording(&folder, &logs, How::Cancelled, &engine.saying("fix the test"));
    drop(logs);

    let logs = Logs::capture();
    phone.tap(mobile::MICROPHONE);
    let quiet = vec![0.0001; 16_000];
    phone.cx.update(|cx| dictation_ui::hear(&quiet, cx));
    phone.tap(dictation_ui::STOP);
    phone.wait("nothing heard", |phone| phone.chat_says().as_deref() == Some(dictation_ui::NOTHING_HEARD));
    written(&phone);
    let empty = recording(&folder, &logs, How::NothingHeard, &quiet);
    assert_ne!(cancelled.id, empty.id);
    assert!(phone.typed().is_empty());
    phone.tap("back");
    phone.tap("settings");
    phone.wait("room taken", |phone| phone.has(STATUS));
    phone.tap(mobile::KEEP_RECORDINGS);
    phone.tap(mobile::DICTATION);
    phone.choose("Off");
    phone.tap(DELETE);
    phone.tap("action-sheet-cancel");
    assert!(folder.join(&cancelled.id).exists());
    assert!(folder.join(&empty.id).exists());
    phone.tap(DELETE);
    phone.tap("delete-recordings");
    phone.wait("the recordings to go", |phone| !phone.has(STATUS));
    assert!(!folder.exists());
}

#[gpui_kit::test]
fn recognition_failure_keeps_the_input_and_the_error(cx: &mut TestAppContext) {
    let (hub, engine) = (TestHub::new(), FakeEngine::new(SCRIPT).failing());
    let (mut phone, dir) = keeping(cx, &hub, &engine);
    let logs = Logs::capture();
    phone.tap(mobile::MICROPHONE);
    say(&phone, &engine, "fix the test");
    phone.take_off_screen();
    phone.wait("the error", |phone| phone.chat_says().is_some());
    written(&phone);
    let kept = recording(&dir.path().join("recordings"), &logs, How::Failed, &engine.saying("fix the test"));
    assert!(kept.ended.unwrap().error.is_some());
}
