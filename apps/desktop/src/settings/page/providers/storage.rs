use client_core::{Hub, refusals};
use client_ui::local_storage::{FolderForm, FolderRow, action};
use gpui_kit::component::input::InputState;
use gpui_kit::{
    App, AppContext as _, Context, Div, Entity, InteractiveElement as _, ParentElement as _, PathPromptOptions, Task,
    TestSupportExt as _, Window, div,
};
use look::{BannerKind, ButtonKind, ControlSize};
use protocol::client::providers::{LocalStorage, StorageOutcome};

use super::management::Editor;

#[derive(Default)]
struct Reading {
    saved: Option<LocalStorage>,
    failed: Option<String>,
    pending: Option<Task<()>>,
}

impl Reading {
    fn refresh(&mut self, hub: &Hub, cx: &mut Context<Self>) {
        let reply = hub.local_storage();
        self.pending = Some(cx.spawn(async move |this, cx| {
            let result = reply.recv().await;
            let _ = this.update(cx, |this, cx| {
                this.pending = None;
                this.failed = None;
                match result {
                    Ok(saved) => this.saved = Some(saved),
                    Err(e) if e.is_unsupported() => this.saved = None,
                    Err(e) => this.failed = Some(refusals::couldnt("check the storage folder", &e)),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }
}

impl Editor {
    pub(super) fn storage(&self, window: &mut Window, cx: &mut App) -> Option<Div> {
        let hub = &self.asking.as_ref()?.hub;
        let key = format!("local-storage-{}", self.within.provider.entity_id());
        let reading = window.use_keyed_state(key, cx, |_, cx| {
            let mut read = Reading::default();
            read.refresh(hub, cx);
            read
        });
        let state = reading.read(cx);
        let reread = reading.clone();
        let check = hub.clone();
        let retry = look::button("retry-folder", ButtonKind::Borderless, ControlSize::Small, "Retry")
            .waiting(state.pending.is_some())
            .on_click(move |_, _, cx| reread.update(cx, |state, cx| state.refresh(&check, cx)));
        let Some(storage) = &state.saved else {
            return state
                .failed
                .clone()
                .map(|why| div().child(look::banner(BannerKind::Warning).child(why).answer(retry)));
        };
        let here = self.within.here;
        let machine = if here { crate::names::HERE.to_owned() } else { self.within.hub_name.clone() };
        let hub = hub.clone();
        let target = reading.clone();
        let change = action("change-folder", ButtonKind::Outlined, "Change…")
            .off(self.disabled(cx) || state.pending.is_some())
            .on_click(move |_, window, cx| {
                Edit::open(&target, &hub, &machine, here, window, cx);
            });
        let warning = state.failed.clone().or_else(|| storage.problem.clone()).map(|message| (message, retry));
        let row = FolderRow {
            path: storage.folder.clone(),
            default: storage.folder == storage.default_folder,
            change,
            warning,
        };
        let id = if row.default { "local-default-folder" } else { "local-custom-folder" };
        Some(div().child(row.draw(window, cx).id(id).test_support()))
    }
}

struct Edit {
    reading: Entity<Reading>,
    hub: Hub,
    input: Entity<InputState>,
    checking: bool,
    error: Option<String>,
    open: bool,
}

impl Edit {
    fn open(reading: &Entity<Reading>, hub: &Hub, machine: &str, here: bool, window: &mut Window, cx: &mut App) {
        let Some(folder) = reading.read(cx).saved.as_ref().map(|s| s.folder.clone()) else { return };
        let input = cx.new(|cx| InputState::new(window, cx).default_value(folder));
        let edit = cx.new(|_| Edit {
            reading: reading.clone(),
            hub: hub.clone(),
            input: input.clone(),
            checking: false,
            error: None,
            open: true,
        });
        let machine = machine.to_owned();
        look::open_dialog(window, cx, move |window, cx| {
            let state = edit.read(cx);
            let saved = state.reading.read(cx).saved.as_ref();
            let original = saved.map_or_default(|s| s.default_folder.clone());
            let target = edit.clone();
            let browse = here.then(|| {
                action("browse-folder", ButtonKind::Outlined, "Browse…")
                    .off(state.checking)
                    .on_click(move |_, window, cx| target.update(cx, |edit, cx| edit.browse(window, cx)))
            });
            let target = edit.clone();
            let reset = action("reset-folder", ButtonKind::Quiet, "Use default")
                .off(state.checking || state.input.read(cx).value().as_ref() == original)
                .on_click(move |_, window, cx| {
                    target.update(cx, |edit, cx| edit.fill(original.clone(), window, cx));
                });
            let save = edit.clone();
            let close = edit.clone();
            FolderForm {
                path: &state.input,
                machine: &machine,
                browse,
                reset,
                checking: state.checking,
                error: state.error.clone(),
            }
            .dialog(window, cx)
            .on_close(move |_, cx| close.update(cx, |edit, _| edit.open = false))
            .on_confirm(move |window, cx| {
                save.update(cx, |edit, cx| edit.save(window, cx));
                false
            })
        });
        input.update(cx, |input, cx| {
            input.focus(window, cx);
            input.select_all(window, cx);
        });
    }

    fn fill(&mut self, path: String, window: &mut Window, cx: &mut Context<Self>) {
        self.error = None;
        self.input.update(cx, |input, cx| input.set_value(path, window, cx));
        cx.notify();
    }

    fn browse(&self, window: &mut Window, cx: &mut Context<Self>) {
        if self.checking {
            return;
        }
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Choose".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else { return };
            let Some(path) = paths.first() else { return };
            let _ = this.update_in(cx, |edit, window, cx| edit.fill(path.to_string_lossy().into_owned(), window, cx));
        })
        .detach();
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.checking {
            return;
        }
        let Some(saved) = &self.reading.read(cx).saved else { return };
        let folder = self.input.read(cx).value().to_string();
        let reply = self.hub.change_local_storage(folder, saved.revision);
        self.checking = true;
        cx.notify();
        let reading = self.reading.clone();
        cx.spawn_in(window, async move |this, cx| {
            let answer = reply.recv().await;
            let _ = cx.update(|_, cx| {
                reading.update(cx, |read, cx| {
                    if let Ok(StorageOutcome::Saved(storage) | StorageOutcome::Changed(storage)) = &answer {
                        read.saved = Some(storage.clone());
                        read.failed = None;
                        cx.notify();
                    }
                });
            });
            let _ = this.update_in(cx, |edit, window, cx| {
                edit.checking = false;
                edit.error = match answer {
                    Ok(StorageOutcome::Saved(_)) => {
                        if edit.open {
                            look::close_dialog(window, cx);
                        }
                        None
                    }
                    Ok(StorageOutcome::Changed(current)) => Some(format!(
                        "The storage folder changed to {}. Save again to use the path you entered.",
                        current.folder
                    )),
                    Ok(StorageOutcome::Refused(why)) => Some(why),
                    Err(e) => Some(refusals::couldnt("change the storage folder", &e)),
                };
                cx.notify();
            });
        })
        .detach();
    }
}
