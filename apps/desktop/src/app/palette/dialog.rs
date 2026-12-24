use client_core::records::Snapshot;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    AppContext as _, ClickEvent, Context, Entity, EventEmitter, ListAlignment, ListOffset, ListState, Window, px,
};
use protocol::client::transcripts::TranscriptsClient;
use protocol::model::{ProjectId, WorkspaceId};

use super::{Choice, Command, Search, commands};
use crate::app::AppView;
use crate::app::archived::Jump;
use crate::home::ArchiveFilter;

struct Visit {
    workspace: WorkspaceId,
    jump: Option<Jump>,
}

impl EventEmitter<Visit> for Palette {}

pub(in crate::app) struct Palette {
    pub(super) transcripts: TranscriptsClient,
    pub(super) records: Snapshot,
    pub(super) commands: Vec<Command>,
    pub(super) current: Option<WorkspaceId>,
    pub(super) recent: Vec<WorkspaceId>,
    pub(super) field: Entity<InputState>,
    pub(super) text: String,
    pub(super) project: Option<ProjectId>,
    pub(super) archive: ArchiveFilter,
    pub(super) rows: Vec<Choice>,
    pub(super) at: usize,
    pub(super) scroll: ListState,
    pub(super) search: Option<Search>,
    pub(super) back: Option<(String, Option<Choice>)>,
}

fn placeholder(expanded: bool) -> &'static str {
    if expanded { "Search prompts and replies…" } else { "Find a workspace or run a command…" }
}

impl AppView {
    pub(crate) fn open_palette(&mut self, expanded: bool, window: &mut Window, cx: &mut Context<Self>) {
        if look::dialog_open(window, cx) || !self.is_connected() {
            return;
        }
        let commands = commands::commands(self, window, cx);
        let field = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder(expanded)));
        let palette = cx.new(|cx| {
            cx.subscribe_in(&field, window, |p: &mut Palette, _, event, window, cx| match event {
                InputEvent::Change => p.typed(cx),
                InputEvent::PressEnter { secondary: true, .. } if p.search.is_none() || Palette::narrow(window) => {
                    p.expand(window, cx);
                }
                InputEvent::PressEnter { .. } => p.choose(window, cx),
                InputEvent::Blur => {
                    if let Some(search) = &mut p.search {
                        search.open_when_ready = false;
                    }
                }
                InputEvent::Focus => {}
            })
            .detach();
            let mut p = Palette {
                commands,
                field: field.clone(),
                transcripts: self.linked.client(),
                records: self.records.clone(),
                current: self.selected().cloned(),
                recent: self.selection.recent().to_vec(),
                project: None,
                archive: ArchiveFilter::Show,
                text: String::new(),
                rows: Vec::new(),
                at: 0,
                scroll: ListState::new(0, ListAlignment::Top, px(100.0)),
                search: expanded.then(Search::default),
                back: None,
            };
            p.rebuild(None, cx);
            p
        });
        self.palette = Some(palette.downgrade());
        cx.subscribe_in(&palette, window, |app, palette, visit: &Visit, window, cx| {
            if !app.visible {
                return;
            }
            palette.update(cx, |p, _| p.stop_asking());
            look::close_dialog(window, cx);
            app.visit_result(visit.workspace.clone(), visit.jump.clone(), window, cx);
        })
        .detach();
        look::open_plain_dialog(window, cx, move |window, cx| {
            // Leave room for a branch and pull request, or a preview beside the transcript results.
            let width = if palette.read(cx).search.is_some() { px(1024.0) } else { px(840.0) };
            let width = width.min(window.viewport_size().width - look::Space::Large.size() * 2.0);
            let closed = palette.clone();
            look::plain_dialog(palette.clone(), width)
                .on_confirm(|_, _| false)
                .on_close(move |_, cx| closed.update(cx, |p, _| p.stop_asking()))
        });
        field.update(cx, |input, cx| input.focus(window, cx));
    }
}

impl Palette {
    pub(super) fn typed(&mut self, cx: &mut Context<Self>) {
        // Several changes in one frame can all report the same final text.
        let value = self.field.read(cx).value();
        if value.as_ref() == self.text {
            return;
        }
        self.text = value.to_string();
        if self.search.is_some() {
            self.search = Some(Search::default());
        }
        self.rebuild(None, cx);
    }

    pub(super) fn rebuild(&mut self, keep: Option<&Choice>, cx: &mut Context<Self>) {
        self.rows = if let Some(search) = &self.search { search.rows() } else { self.quick() };
        self.at = keep
            .and_then(|c| self.rows.iter().position(|row| row == c))
            .or_else(|| self.rows.iter().position(|row| !matches!(row, Choice::Heading(_))))
            .unwrap_or(0);
        self.scroll.reset(self.scrolling());
        if self.at > 0 {
            self.scroll.scroll_to(ListOffset { item_ix: self.at - 1, offset_in_item: px(0.0) });
        }
        self.request(cx);
        cx.notify();
    }

    fn reset_field(&mut self, text: String, window: &mut Window, cx: &mut Context<Self>) {
        self.text = text;
        self.field.update(cx, |input, cx| {
            input.set_placeholder(placeholder(self.search.is_some()), window, cx);
            if input.value().as_ref() != self.text {
                input.set_value(self.text.clone(), window, cx);
                input.set_selected_range(self.text.len()..self.text.len(), cx);
            }
            input.focus(window, cx);
        });
        window.refresh();
    }

    pub(super) fn expand(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.search.is_some() {
            self.show_preview(window, cx);
            return;
        }
        self.back = Some((self.text.clone(), self.rows.get(self.at).cloned()));
        self.search = Some(Search::default());
        let query = if self.text.trim_start().starts_with('>') { String::new() } else { self.text.clone() };
        self.reset_field(query, window, cx);
        self.rebuild(None, cx);
    }

    pub(super) fn leave(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.showing_preview(window) {
            self.show_results(window, cx);
        } else if self.back.is_some() {
            self.return_to_quick(window, cx);
        } else {
            self.stop_asking();
            look::close_dialog(window, cx);
        }
    }

    pub(super) fn return_to_quick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (text, keep) = self.back.take().unwrap_or_else(|| (self.text.clone(), None));
        self.search = None;
        self.reset_field(text, window, cx);
        self.rebuild(keep.as_ref(), cx);
    }

    pub(super) fn step(&mut self, by: isize, cx: &mut Context<Self>) {
        if self.rows.is_empty() {
            return;
        }
        for _ in 0..self.rows.len() {
            self.at = crate::app::wrapped_step(self.at, by, self.rows.len());
            if !matches!(self.rows[self.at], Choice::Heading(_)) {
                break;
            }
        }
        // Wrapping up can land on an item the list hasn't measured yet.
        if self.at + 1 == self.scrolling() {
            self.scroll.scroll_to_end();
        } else if self.at < self.scrolling() {
            self.scroll.scroll_to_reveal_item(self.at);
        }
        self.preview(0, cx);
        cx.notify();
    }

    pub(super) fn scrolling(&self) -> usize {
        self.rows.len()
            - usize::from(
                !self.text.trim().is_empty()
                    && !self.text.trim_start().starts_with('>')
                    && self.rows.last() == Some(&Choice::Search),
            )
    }

    pub(super) fn click(&mut self, at: usize, event: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        let changed = self.at != at;
        self.at = at;
        if let Some(search) = &self.search {
            if changed {
                self.preview(0, cx);
            } else if search.error.is_some() {
                self.preview(search.offset, cx);
            }
            self.field.update(cx, |input, cx| input.focus(window, cx));
            if Self::narrow(window) {
                self.show_preview(window, cx);
                return;
            }
            if event.click_count() != 2 {
                return;
            }
        }
        self.choose(window, cx);
    }

    pub(super) fn choose(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(choice) = self.rows.get(self.at).cloned() else { return };
        match choice {
            Choice::Heading(_) => {}
            Choice::Search => self.expand(window, cx),
            Choice::Commands => {
                self.reset_field("> ".to_owned(), window, cx);
                self.rebuild(None, cx);
            }
            Choice::Run(i) => {
                let action = self.commands[i].action.boxed_clone();
                look::close_dialog(window, cx);
                window.dispatch_action(action, cx);
            }
            Choice::Workspace(_) if self.search.is_some() => {
                if self.search.as_ref().is_some_and(|s| s.exchange.is_none()) {
                    self.show_preview(window, cx);
                }
                self.open_match(cx);
            }
            Choice::Workspace(id) => cx.emit(Visit { workspace: id, jump: None }),
        }
    }

    pub(super) fn open_match(&mut self, cx: &mut Context<Self>) {
        let Some(Choice::Workspace(id)) = self.rows.get(self.at) else { return };
        let Some(search) = &mut self.search else { return };
        if !search.current() {
            return;
        }
        let Some(exchange) = &search.exchange else {
            // Enter or a second click can arrive while the hub is still sending the exchange.
            search.open_when_ready = search.error.is_none();
            return;
        };
        let Some(found) = &search.matches else { return };
        let jump = Jump {
            workspace: id.clone(),
            chat: exchange.chat.clone(),
            seq: exchange.seq,
            place: exchange.place,
            query: found.query.clone(),
        };
        cx.emit(Visit { workspace: id.clone(), jump: Some(jump) });
    }
}
