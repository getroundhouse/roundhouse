use client_core::{Data, refusals};
use client_ui::local_storage::{FolderForm, FolderRow, action};
use client_ui::{CommandHandle, QueryHandle, use_query};
use gpui_kit::component::input::InputState;
use gpui_kit::{
    App, AppContext as _, Context, Div, Entity, EntityId, InteractiveElement as _, ParentElement as _,
    PathPromptOptions, TestSupportExt as _, Window, div,
};
use look::{BannerKind, ButtonKind, ControlSize};
use protocol::client::providers::{LocalStorage, ProvidersClient};

pub(super) fn row(
    api: ProvidersClient,
    owner: EntityId,
    hub_name: &str,
    here: bool,
    busy: bool,
    window: &mut Window,
    cx: &mut App,
) -> Option<Div> {
    let key = format!("local-storage-{owner}");
    let saved = use_query(key, api.storage(), window, cx);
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
    let machine = if here { crate::names::HERE.to_owned() } else { hub_name.to_owned() };
    let target = saved.clone();
    let change = action("change-folder", ButtonKind::Outlined, "Change…").off(busy || saved.is_reading(cx)).on_click(
        move |_, window, cx| {
            let edit = Edit::open(&target, &api, &machine, here, window, cx);
            editing.update(cx, |editing, _| *editing = edit);
        },
    );
    let warning = storage.problem.clone().map(|message| (message, retry));
    let row =
        FolderRow { path: storage.folder.clone(), default: storage.folder == storage.default_folder, change, warning };
    let id = if row.default { "local-default-folder" } else { "local-custom-folder" };
    Some(div().child(row.draw(window, cx).id(id).test_support()))
}

struct Edit {
    saved: QueryHandle<LocalStorage>,
    api: ProvidersClient,
    input: Entity<InputState>,
    save: CommandHandle,
    moved: bool,
    open: bool,
}

impl Edit {
    fn open(
        saved: &QueryHandle<LocalStorage>,
        api: &ProvidersClient,
        machine: &str,
        here: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Entity<Self>> {
        let folder = saved.read(cx).ready()?.folder.clone();
        let input = cx.new(|cx| InputState::new(window, cx).default_value(folder));
        let edit = cx.new(|cx| Edit {
            saved: saved.clone(),
            api: api.clone(),
            input: input.clone(),
            save: CommandHandle::new(cx),
            moved: false,
            open: true,
        });
        let (machine, kept) = (machine.to_owned(), edit.clone());
        look::open_dialog(window, cx, move |window, cx| {
            let state = edit.read(cx);
            let saved = state.saved.read(cx);
            let checking = state.save.status(cx).is_waiting() || state.saved.is_reading(cx);
            let error = match saved {
                Data::Failed(error) => {
                    let why = refusals::couldnt("check the storage folder", &(*error).into());
                    Some(format!("{}. Choose Save to check again.", why.trim_end_matches('.')))
                }
                Data::Ready(storage) if state.moved => Some(format!(
                    "The storage folder changed to {}. Save again to use the path you entered.",
                    storage.folder
                )),
                Data::Ready(_) | Data::Waiting => state.save.status(cx).failure().map(str::to_owned),
            };
            let original = saved.ready().map_or_default(|s| s.default_folder.clone());
            let target = edit.clone();
            let browse = here.then(|| {
                action("browse-folder", ButtonKind::Outlined, "Browse…")
                    .off(checking)
                    .on_click(move |_, window, cx| target.update(cx, |_, cx| Self::browse(window, cx)))
            });
            let target = edit.clone();
            let reset = action("reset-folder", ButtonKind::Quiet, "Use default")
                .off(checking || saved.ready().is_none() || state.input.read(cx).value().as_ref() == original)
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
        (self.save, self.moved) = (CommandHandle::new(cx), false);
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
        if self.saved.is_reading(cx) {
            return;
        }
        let Some(revision) = self.saved.read(cx).ready().map(|saved| saved.revision) else {
            self.saved.refresh(cx);
            return;
        };
        let folder = self.input.read(cx).value().to_string();
        self.moved = false;
        self.save.start_in(
            "change the storage folder",
            self.api.change_storage(folder, revision),
            |edit: &mut Self, outcome, window, cx| {
                edit.saved.refresh_after_change(cx);
                edit.moved = outcome == refusals::StorageSave::Changed;
                if edit.open && !edit.moved {
                    look::close_dialog(window, cx);
                }
            },
            window,
            cx,
        );
    }
}
