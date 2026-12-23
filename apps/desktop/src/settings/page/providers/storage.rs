use client_core::{Data, Hub, refusals};
use client_ui::local_storage::{FolderForm, FolderRow, action};
use client_ui::{CommandHandle, QueryHandle, use_query};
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
        // The page holds the edit, so it still hears about a save after Escape puts the dialog away.
        let editing = window.use_keyed_state("storage-edit", cx, |_, _| None);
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
                let edit = Edit::open(&target, &hub, &machine, here, window, cx);
                editing.update(cx, |editing, _| *editing = edit);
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
    save: CommandHandle,
    /// Where another device put the folder while this one was choosing.
    moved: Option<String>,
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
    ) -> Option<Entity<Self>> {
        let folder = saved.read(cx).ready()?.folder.clone();
        let input = cx.new(|cx| InputState::new(window, cx).default_value(folder));
        let edit = cx.new(|cx| Edit {
            saved: saved.clone(),
            hub: hub.clone(),
            input: input.clone(),
            save: CommandHandle::new(cx),
            moved: None,
            open: true,
        });
        let (machine, kept) = (machine.to_owned(), edit.clone());
        look::open_dialog(window, cx, move |window, cx| {
            let state = edit.read(cx);
            let (save, moved) = (state.save.status(cx), state.moved.as_ref());
            let checking = save.is_waiting();
            let error = save.failure().map(str::to_owned).or_else(|| {
                moved.map(|to| format!("The storage folder changed to {to}. Save again to use the path you entered."))
            });
            let original = state.saved.read(cx).ready().map_or_default(|s| s.default_folder.clone());
            let target = edit.clone();
            let browse = here.then(|| {
                action("browse-folder", ButtonKind::Outlined, "Browse…")
                    .off(checking)
                    .on_click(move |_, window, cx| target.update(cx, |_, cx| Self::browse(window, cx)))
            });
            let target = edit.clone();
            let reset = action("reset-folder", ButtonKind::Quiet, "Use default")
                .off(checking || state.input.read(cx).value().as_ref() == original)
                .on_click(move |_, window, cx| {
                    target.update(cx, |edit, cx| edit.fill(original.clone(), window, cx));
                });
            let save = edit.clone();
            let close = edit.clone();
            FolderForm { path: &state.input, machine: &machine, browse, reset, checking, error }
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
        Some(kept)
    }

    fn fill(&mut self, path: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.save.status(cx).is_waiting() {
            return;
        }
        (self.save, self.moved) = (CommandHandle::new(cx), None);
        self.input.update(cx, |input, cx| input.set_value(path, window, cx));
        cx.notify();
    }

    fn browse(window: &mut Window, cx: &mut Context<Self>) {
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

    fn save(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Some(revision) = self.saved.read(cx).ready().map(|saved| saved.revision) else { return };
        let folder = self.input.read(cx).value().to_string();
        self.moved = None;
        self.save.start_then(
            "change the storage folder",
            &self.hub,
            |api: ProvidersClient| api.change_storage(folder, revision),
            Self::answered,
            window,
            cx,
        );
    }

    fn answered(&mut self, outcome: StorageOutcome, window: &mut Window, cx: &mut Context<Self>) {
        match outcome {
            StorageOutcome::Saved(storage) => {
                self.saved.set(storage, cx);
                if self.open {
                    look::close_dialog(window, cx);
                }
            }
            StorageOutcome::Changed(storage) => {
                self.moved = Some(storage.folder.clone());
                self.saved.set(storage, cx);
                cx.notify();
            }
            // The command says why.
            StorageOutcome::Refused(_) => {}
        }
    }
}
