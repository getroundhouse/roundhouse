use std::rc::Rc;

use client_core::Hub;
use client_core::add_project::{AddProject, Ask, Pause, Stepped, Toward, Turn, accounts_connected};
use client_core::records::Snapshot;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{App, AppContext as _, Context, Entity, ScrollStrategy, Subscription, UniformListScrollHandle, Window};
use protocol::model::GithubRepositoryId;

use super::drawn;

const SEARCH: &str = "Search your repositories on GitHub";
const NAME: &str = "Project name";

pub(crate) type InPlace = Rc<dyn Fn(&mut Window, &mut App)>;

pub(crate) struct Opened {
    /// `None` on another machine's hub.
    pub(crate) folder: Option<InPlace>,
    pub(crate) connect: InPlace,
}

pub(crate) struct Adding {
    hub: Hub,
    /// As the window last read them. They name the accounts that can see each repository.
    pub(super) records: Snapshot,
    pub(super) state: AddProject,
    pub(super) search: Entity<InputState>,
    pub(super) address: Entity<InputState>,
    pub(super) connect: InPlace,
    /// Whether the hub is on this computer, so its folders can be chosen.
    pub(super) local: bool,
    /// Moving the pick with the keys keeps the picked row in sight of it.
    pub(super) scroll: UniformListScrollHandle,
    /// The build the owner tries out in the app, where the settled design's clicks work.
    pub(super) trial: Option<super::trial::Trial>,
    _typing: [Subscription; 2],
}

/// Returns the dialog, which the window tells of the records as they change.
pub(crate) fn open(hub: Hub, records: Snapshot, opened: Opened, window: &mut Window, cx: &mut App) -> Entity<Adding> {
    let Opened { folder, connect } = opened;
    let search = cx.new(|cx| InputState::new(window, cx).placeholder(SEARCH));
    let case = super::design::case();
    let (says, typed) = match super::design::settled() {
        Some(settled) => (settled.placeholder(), settled.name),
        None => (case.named_for().unwrap_or(NAME), case.name),
    };
    let address = cx.new(|cx| InputState::new(window, cx).placeholder(says).default_value(typed));
    let fields = (search.clone(), address);
    let local = folder.is_some();
    let adding = cx.new(|cx| Adding::new(hub, records, connect, fields, cx));
    adding.update(cx, |adding, cx| {
        adding.local = local;
        if super::design::trial() {
            adding.trial = Some(super::trial::Trial::new(window, cx));
        }
    });
    let drawn = adding.clone();
    look::open_dialog(window, cx, move |_, cx| drawn::dialog(&drawn, folder.clone(), cx));
    // After opening, which focuses the dialog itself.
    search.update(cx, |search, cx| search.focus(window, cx));
    adding
}

impl Adding {
    /// Takes the window's newest records, so an account's name GitHub gave since the dialog opened shows.
    pub(crate) fn take_records(&mut self, records: Snapshot, cx: &mut Context<Self>) {
        self.records = records;
        cx.notify();
    }
}

impl Adding {
    fn new(
        hub: Hub,
        records: Snapshot,
        connect: InPlace,
        (search, address): (Entity<InputState>, Entity<InputState>),
        cx: &mut Context<Self>,
    ) -> Self {
        let searching = cx.subscribe(&search, |this, search, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                let typed = search.read(cx).value().to_string();
                if let Some(pause) = this.state.search_typed(&typed) {
                    Self::wait_out(pause, cx);
                }
                cx.notify();
            }
        });
        let typing = cx.subscribe(&address, |_, _, _: &InputEvent, cx| cx.notify());
        let (state, first) = AddProject::open(accounts_connected(&records));
        let scroll = UniformListScrollHandle::new();
        let adding = Self {
            hub,
            records,
            state,
            search,
            address,
            connect,
            local: true,
            scroll,
            trial: None,
            _typing: [searching, typing],
        };
        if let Some(first) = first {
            adding.ask(first, cx);
        }
        adding
    }

    fn wait_out(Pause { turn, wait }: Pause, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(wait).await;
            let _ = this.update(cx, |this, cx| this.pause_ended(turn, cx));
        })
        .detach();
    }

    fn pause_ended(&mut self, turn: Turn, cx: &mut Context<Self>) {
        if let Some(ask) = self.state.pause_ended(turn) {
            self.ask(ask, cx);
        }
    }

    pub(super) fn more(&mut self, cx: &mut Context<Self>) {
        if let Some(ask) = self.state.more() {
            self.ask(ask, cx);
        }
    }

    pub(super) fn try_again(&mut self, cx: &mut Context<Self>) {
        if let Some(ask) = self.state.try_again() {
            self.ask(ask, cx);
            cx.notify();
        }
    }

    fn ask(&self, ask: Ask, cx: &mut Context<Self>) {
        let reply = self.hub.ask(ask.request.clone());
        cx.spawn(async move |this, cx| {
            let read = reply.recv().await;
            let _ = this.update(cx, |this, cx| {
                this.state.read(&ask, read);
                cx.notify();
            });
        })
        .detach();
    }

    /// Empties the address, which would be added in its place.
    pub(super) fn choose(&mut self, id: GithubRepositoryId, window: &mut Window, cx: &mut Context<Self>) {
        self.state.choose(id);
        let _ = window;
        cx.notify();
    }

    /// Says whether it moved, so a key that didn't is left to the search.
    pub(super) fn step(&mut self, toward: Toward, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(Stepped { at, more }) = self.state.step(toward) else { return false };
        self.address.update(cx, |address, cx| address.set_value("", window, cx));
        self.scroll.scroll_to_item(at, ScrollStrategy::Nearest);
        if let Some(more) = more {
            self.ask(more, cx);
        }
        cx.notify();
        true
    }

    /// The project is the one already there if it was added before. What fails is said in the dialog.
    pub(super) fn add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let adding = self.state.add();
        cx.notify();
        let Some(request) = adding else { return };
        let reply = self.hub.ask(request);
        let handle = window.window_handle();
        cx.spawn(async move |this, cx| {
            let added = reply.recv().await;
            let _ = handle.update(cx, |_, window, cx| {
                let shown = this.update(cx, |this, cx| {
                    cx.notify();
                    this.state.added(added).is_some()
                });
                if matches!(shown, Ok(true)) {
                    look::close_dialog(window, cx);
                }
            });
        })
        .detach();
    }
}
