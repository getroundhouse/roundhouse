//! The dialog's state, which `client_core::add_project` holds, and what's typed and done in it, passed on to that and
//! asked of the hub.

use std::rc::Rc;

use client_core::Hub;
use client_core::add_project::{AddProject, Ask, Pause, Stepped, Toward, Turn, accounts_connected};
use client_core::records::Snapshot;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{App, AppContext as _, Context, Entity, ScrollStrategy, Subscription, UniformListScrollHandle, Window};
use protocol::model::GithubRepositoryId;

use super::drawn;

/// What the search says while it's empty.
const SEARCH: &str = "Search your repositories on GitHub";
/// What the address field says while it's empty: an address of the kind it takes.
const ADDRESS: &str = "https://gitlab.com/owner/repository.git";

/// Something the window does in the dialog's place, once it's closed.
pub(crate) type InPlace = Rc<dyn Fn(&mut Window, &mut App)>;

/// What the window does for the dialog, in its place.
pub(crate) struct Opened {
    /// Opens the folder picker, which adds a checkout on this machine, on this machine's hub, and `None` on another.
    pub(crate) folder: Option<InPlace>,
    /// Opens Git in Settings, where a GitHub account is connected.
    pub(crate) connect: InPlace,
}

/// The dialog: what `client_core` holds of it, the fields typed in, and the hub it asks.
pub(crate) struct Adding {
    hub: Hub,
    /// The hub's records, as the window last read them, which name the accounts that can see each repository.
    pub(super) records: Snapshot,
    pub(super) state: AddProject,
    pub(super) search: Entity<InputState>,
    pub(super) address: Entity<InputState>,
    pub(super) connect: InPlace,
    /// Where the list is scrolled, which moving the pick with the keys keeps the picked row in sight of.
    pub(super) scroll: UniformListScrollHandle,
    _typing: [Subscription; 2],
}

/// Opens the dialog over `window`, adding to `hub`, whose records are `records`, with the search's field focused, and
/// asks for every repository its GitHub accounts can see, if it has any. Returns the dialog, which the window tells of
/// the records as they change.
pub(crate) fn open(hub: Hub, records: Snapshot, opened: Opened, window: &mut Window, cx: &mut App) -> Entity<Adding> {
    let Opened { folder, connect } = opened;
    let search = cx.new(|cx| InputState::new(window, cx).placeholder(SEARCH));
    let address = cx.new(|cx| InputState::new(window, cx).placeholder(ADDRESS));
    let fields = (search.clone(), address);
    let adding = cx.new(|cx| Adding::new(hub, records, connect, fields, cx));
    let drawn = adding.clone();
    look::open_dialog(window, cx, move |_, cx| drawn::dialog(&drawn, folder.clone(), cx));
    // After opening, which focuses the dialog itself.
    search.update(cx, |search, cx| search.focus(window, cx));
    adding
}

impl Adding {
    /// Takes the hub's records as they are now, so an account's name GitHub gave since it opened shows.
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
            }
        });
        let typing = cx.subscribe(&address, |this, address, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                let typed = address.read(cx).value().to_string();
                this.state.address_typed(&typed);
                cx.notify();
            }
        });
        let (state, first) = AddProject::open(accounts_connected(&records));
        let scroll = UniformListScrollHandle::new();
        let adding = Self { hub, records, state, search, address, connect, scroll, _typing: [searching, typing] };
        if let Some(first) = first {
            adding.ask(first, cx);
        }
        adding
    }

    /// Asks for what's searched once typing has paused, unless more is typed first.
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

    /// Asks for the next page, as the list is scrolled to its end.
    pub(super) fn more(&mut self, cx: &mut Context<Self>) {
        if let Some(ask) = self.state.more() {
            self.ask(ask, cx);
        }
    }

    /// Asks for every repository again, once the hub couldn't list them.
    pub(super) fn try_again(&mut self, cx: &mut Context<Self>) {
        if let Some(ask) = self.state.try_again() {
            self.ask(ask, cx);
            cx.notify();
        }
    }

    /// Asks the hub for the page `ask` is for, and takes what it says.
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

    /// Picks the repository `id`, and empties the address, which would be added in its place.
    pub(super) fn choose(&mut self, id: GithubRepositoryId, window: &mut Window, cx: &mut Context<Self>) {
        self.state.choose(id);
        self.address.update(cx, |address, cx| address.set_value("", window, cx));
        cx.notify();
    }

    /// Moves the pick a row `toward` the list's end or its start, as Down and Up in the search do, keeping the picked
    /// row in sight and reading the next page once the last is picked. Says whether it moved, so a key that didn't is
    /// left to the search.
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

    /// Adds the address typed, or else the repository picked, and closes the dialog once the hub has the project, which
    /// is the one already there if it was added before. What fails is said in the dialog.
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
