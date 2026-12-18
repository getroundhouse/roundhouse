use std::path::Path;

use desktop::workspace_pane::LIVE_LINE;
use dictation::empty_model::{self, HALF, MODEL, OTHER_HALF};
use dictation::fake::FakeEngine;
use fetching::serving::{Reply, serve};
use gpui_kit::test::TestWindowExt as _;

use super::super::steps::DictateWith;
use super::Driver;
use crate::support::made_up_model::{made_up, put};

impl Driver {
    pub(super) fn microphones(&mut self, names: &[&str]) {
        let devices = sound::Microphones {
            default_name: names.first().map(|name| (*name).to_string()),
            inputs: names.iter().map(|&name| sound::MicrophoneChoice { id: name.into(), name: name.into() }).collect(),
        };
        self.cx.update(|cx| desktop::dictating::show_microphones(devices, cx));
    }

    #[expect(clippy::unwrap_used, reason = "a failed step invalidates the scene")]
    pub(super) fn dictate(&mut self, with: &DictateWith, said: &str, shows: &str) {
        let words: Vec<&str> = said.split(' ').collect();
        let engine = FakeEngine::new(&words);
        let audio = engine.saying(said);
        self.cx.update(|cx| desktop::dictating::use_engine(engine, cx));
        self.until("dictation to be ready", |d| d.cx.update(|cx| desktop::dictating::is_ready(cx)));
        match with {
            DictateWith::Microphone => self.click("dictate"),
            DictateWith::Keys => {
                self.cx
                    .update_window(self.handle, |_, window, cx| {
                        window.dispatch_event(
                            gpui_kit::PlatformInput::KeyDown(gpui_kit::KeyDownEvent {
                                keystroke: gpui_kit::Keystroke::parse("alt-space").unwrap(),
                                is_held: false,
                                prefer_character_input: false,
                            }),
                            cx,
                        );
                    })
                    .unwrap();
            }
        }
        self.cx.update(|cx| dictation_ui::hear(&audio, cx));
        self.until(&format!("the live text to be {shows:?}"), |d| {
            let live =
                |window: &gpui_kit::Window| window.try_find(LIVE_LINE).and_then(|l| l.label().map(str::to_string));
            d.cx.update_window(d.handle, |_, window, _| live(window)).unwrap().as_deref() == Some(shows)
        });
    }

    /// Half the model is here and the rest comes from a server that sends nothing of it, so the download stalls.
    #[expect(clippy::unwrap_used, reason = "a failed step invalidates the scene")]
    pub(super) fn stall_dictation_download(&mut self) {
        // Says the file is all there, and sends none of it until the gallery ends.
        let (stalled, _never) =
            Reply::cut_off(Vec::new(), usize::try_from(OTHER_HALF.size_bytes).unwrap()).held_after(0);
        let server = serve(vec![(OTHER_HALF.path.to_string(), vec![stalled])]).unwrap();
        let models = self.dir.join("models");
        empty_model::put(&models, &[HALF]).unwrap();
        let load = |_: &Path| Ok(FakeEngine::new(&[]));
        self.cx.update(|cx| desktop::dictating::use_model(models, MODEL, server.base, load, cx));
    }

    /// Puts a model here as big as the real one says it is, so turning dictation on has it ready at once.
    #[expect(clippy::unwrap_used, reason = "a failed step invalidates the scene")]
    pub(super) fn dictation_model_here(&mut self) {
        let models = self.dir.join("models");
        empty_model::put(&models, MODEL.files).unwrap();
        let load = |_: &Path| Ok(FakeEngine::new(&[]));
        self.cx.update(|cx| desktop::dictating::use_model(models, MODEL, String::new(), load, cx));
    }

    #[expect(clippy::unwrap_used, reason = "a failed step invalidates the scene")]
    pub(super) fn fail_dictation_download(&mut self) {
        let (files, bodies) = made_up(&["coreml/vocab.json", "coreml/encoder.mlmodelc/weights/weight.bin"], 1000);
        let models = self.dir.join("models");
        put(&models, &files, &files.files[0], &bodies[0]);
        let server = serve(Vec::new()).unwrap();
        let load = |_: &Path| Ok(FakeEngine::new(&[]));
        self.cx.update(|cx| desktop::dictating::use_model(models, files, server.base, load, cx));
    }

    pub(super) fn keep_recordings(&mut self, bytes: u64) {
        self.cx.update(|cx| {
            desktop::dictating::keep_recordings(true, cx);
            desktop::dictating::recordings_take(bytes, cx);
        });
    }
}
