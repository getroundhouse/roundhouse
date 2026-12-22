use client_core::{Data, Hub, refusals};
use client_ui::local_storage::{FolderForm, FolderRow, action};
use client_ui::{QueryHandle, use_query};
use gpui_kit::component::input::InputState;
use gpui_kit::{
    App, AppContext as _, Context, Div, Entity, InteractiveElement as _, ParentElement as _, PathPromptOptions,
    TestSupportExt as _, Window, div,
};
use look::{BannerKind, ButtonKind, ControlSize};
use protocol::client::providers::{LocalStorage, ProvidersClient, StorageOutcome};

use super::management::Editor;

impl Editor {
    pub(super) fn storage(&self, window: &mut Window, cx: &mut App) -> Option<Div> {
        let hub = &self.asking.as_ref()?.hub;
        let key = format!("local-storage-{}", self.within.provider.entity_id());
        let saved = use_query(key, hub, |api: ProvidersClient| api.storage(), window, cx);
        let again = saved.clone();
        let retry = look::button("retry-folder", ButtonKind::Borderless, ControlSize::Small, "Retry")
            .waiting(saved.is_reading(cx))
            .on_click(move |_, _, cx| again.refresh(cx));
        let storage = match saved.read(cx) {
            Data::Ready(storage) => storage,
            Data::Waiting | Data::Failed(rrpc::Error::Unsupported) => return None,
            Data::Failed(error) => {
                let why = refusals::couldnt("check the storage folder", &(*error).into());
                return Some(div().child(look::banner(BannerKind::Warning).child(why).answer(retry)));
            }
        };
        let here = self.within.here;
        let machine = if here { crate::names::HERE.to_owned() } else { self.within.hub_name.clone() };
        let hub = hub.clone();
        let target = saved.clone();
        let change = action("change-folder", ButtonKind::Outlined, "Change…")
            .off(self.disabled(cx) || saved.is_reading(cx))
            .on_click(move |_, window, cx| {
                Edit::open(&target, &hub, &machine, here, window, cx);
            });
        let warning = storage.problem.clone().map(|message| (message, retry));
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
    saved: QueryHandle<LocalStorage>,
    hub: Hub,
    input: Entity<InputState>,
    checking: bool,
    error: Option<String>,
    open: bool,
}

impl Edit {
    fn open(
        saved: &QueryHandle<LocalStorage>,
        hub: &Hub,
        machine: &str,
        here: bool,
        window: &mut Window,
        cx: &mut App,
    ) {
        let Some(folder) = saved.read(cx).ready().map(|s| s.folder.clone()) else { return };
        let input = cx.new(|cx| InputState::new(window, cx).default_value(folder));
        let edit = cx.new(|_| Edit {
            saved: saved.clone(),
            hub: hub.clone(),
            input: input.clone(),
            checking: false,
            error: None,
            open: true,
        });
        let machine = machine.to_owned();
        look::open_dialog(window, cx, move |window, cx| {
            let state = edit.read(cx);
            let original = state.saved.read(cx).ready().map_or_default(|s| s.default_folder.clone());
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
        let Some(saved) = self.saved.read(cx).ready() else { return };
        let folder = self.input.read(cx).value().to_string();
        let reply = self.hub.change_local_storage(folder, saved.revision);
        self.checking = true;
        cx.notify();
        let saved = self.saved.clone();
        cx.spawn_in(window, async move |this, cx| {
            let answer = reply.recv().await;
            let _ = cx.update(|_, cx| {
                if let Ok(StorageOutcome::Saved(storage) | StorageOutcome::Changed(storage)) = &answer {
                    saved.set(storage.clone(), cx);
                }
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
