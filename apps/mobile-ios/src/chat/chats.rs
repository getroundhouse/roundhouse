use std::cmp::Reverse;
use std::sync::Arc;

use client_core::SelectedChat;
use client_core::refusals::{couldnt, couldnt_call, edited};
use gpui_kit::assets::IconName;
use gpui_kit::{App, Context, Pixels, Task, WeakEntity, Window, px};
use look::{Menu, NoteKind, Space};
use protocol::client::chat_lists::{ChatList, ChatRow};
use protocol::client::chats::ChatsClient;
use protocol::model::{AgentDescription, ChatId};

use super::over::Over;
use super::view::ChatView;

/// Room for a title of a few words beside how long ago, which any phone's width leaves. A longer title is cut short.
const WIDTH: Pixels = px(320.0);

pub(super) fn chats_menu(this: WeakEntity<ChatView>) -> impl Fn(Menu, &mut Window, &mut App) -> Menu + 'static {
    move |menu, window, cx| {
        let Some(chat) = this.upgrade() else { return menu };
        let mut menu = menu.width(WIDTH.min(crate::safe_area::width(window, cx) - Space::Medium.size() * 2.0));
        let chat = chat.read(cx);
        let records = chat.feed.snapshot();
        let choices = chat.models.agents_to_choose(&chat.workspace.provider, records.agents());
        let shown = chat.chat();
        let chats = chat.reads.list.as_ref().map_or(&[][..], |list| list.chats.as_slice());
        for chat in chats.iter().filter(|chat| chat.is_open()) {
            let (this, id) = (this.clone(), chat.id.clone());
            let row = look::menu_row(chat.label().to_string()).chosen(shown == Some(&chat.id));
            let row = match why_it_needs_a_look(chat) {
                Some(why) if shown != Some(&chat.id) => row.note(why, NoteKind::Count),
                Some(_) | None => row,
            };
            menu = menu.row(row.on_choose(move |_, cx| {
                let _ = this.update(cx, |chat, cx| chat.open_chat(&id, false, cx));
            }));
        }
        menu = new_chat_rows(menu.separator(), &this, choices);
        let mut closed: Vec<(&ChatRow, i64)> =
            chats.iter().filter_map(|chat| Some((chat, chat.closed_at_ms?))).collect();
        if closed.is_empty() {
            return menu;
        }
        closed.sort_by_key(|(_, closed_at_ms)| Reverse(*closed_at_ms));
        menu = menu.separator().label("Closed chats");
        let now_ms = look::now_ms(cx);
        for (chat, closed_at_ms) in closed {
            let (this, id) = (this.clone(), chat.id.clone());
            let ago = look::ago(closed_at_ms, now_ms);
            let row = look::menu_row(chat.label().to_string()).note(ago, NoteKind::Detail);
            menu = menu.row(row.on_choose(move |_, cx| {
                let _ = this.update(cx, |chat, cx| chat.reopen(id.clone(), cx));
            }));
        }
        menu
    }
}

/// One for each agent when there's a choice, and otherwise one for the agent of the chat showing.
fn new_chat_rows(mut menu: Menu, this: &WeakEntity<ChatView>, choices: Vec<AgentDescription>) -> Menu {
    let row = |label: String| look::menu_row(label).icon(IconName::MessageSquarePlus);
    if choices.is_empty() {
        let this = this.clone();
        return menu.row(row("New chat".into()).on_choose(move |_, cx| {
            let _ = this.update(cx, ChatView::new_chat);
        }));
    }
    for agent in choices {
        let (this, kind) = (this.clone(), agent.kind);
        menu = menu.row(row(format!("New {} chat", agent.name)).on_choose(move |_, cx| {
            let _ = this.update(cx, |chat, cx| chat.new_chat_with(kind, cx));
        }));
    }
    menu
}

fn why_it_needs_a_look(chat: &ChatRow) -> Option<&'static str> {
    let alerts = client_core::marking::Alerts::chat(chat);
    if alerts.waiting_for_approval > 0 {
        Some("Waiting")
    } else if alerts.unread > 0 {
        Some("Unread")
    } else {
        None
    }
}

#[derive(Default)]
pub(super) struct Reads {
    list: Option<Arc<ChatList>>,
    target: Option<ChatId>,
    tabs: Option<Task<()>>,
    opening: Option<Task<()>>,
    pub(super) selected: Option<(std::rc::Rc<client_ui::EditorReads>, Task<()>)>,
}

impl ChatView {
    pub(super) fn follow_chats(&mut self, cx: &mut Context<Self>) {
        let watch = self.hub.chat_list(&self.workspace.id);
        self.reads.tabs = Some(cx.spawn(async move |this, cx| {
            loop {
                let result = watch.fresh();
                let updated = this.update(cx, |chat, cx| match result {
                    Ok(Some(list)) => chat.set_chats(&list, cx),
                    Ok(None) => {}
                    Err(error) => {
                        chat.reads.list = None;
                        chat.say(&couldnt_call("list the chats", error), cx);
                    }
                });
                if updated.is_err() || watch.changed().recv_async().await.is_err() {
                    break;
                }
            }
        }));
    }

    fn set_chats(&mut self, list: &Arc<ChatList>, cx: &mut Context<Self>) {
        let previous = self.reads.list.replace(list.clone());
        cx.notify();
        if let Some(id) = &self.reads.target {
            let includes = |list: &ChatList| list.chats.iter().any(|s| &s.id == id && s.is_open());
            // A link or creation reply may lead the list. Only a transition out of the list proves closure.
            if includes(list) || !previous.as_deref().is_some_and(includes) {
                return;
            }
            self.reads.selected = None;
            self.reads.target = None;
        }
        if let Some(chat) = list.last_worked_in() {
            self.open_chat(&chat.id, false, cx);
        } else {
            self.ensure_chat(cx);
        }
    }

    pub(super) fn open_chat(&mut self, id: &ChatId, mut linked: bool, cx: &mut Context<Self>) {
        if self.reads.target.as_ref() == Some(id) {
            return;
        }
        self.error = None;
        self.reads.target = Some(id.clone());
        let watch = std::rc::Rc::new(client_ui::EditorReads::new(&self.hub, &self.workspace.id, id));
        let id = id.clone();
        self.reads.selected = Some((
            watch.clone(),
            cx.spawn(async move |this, cx| {
                loop {
                    let updated = this.update(cx, |chat, cx| {
                        if !chat
                            .reads
                            .selected
                            .as_ref()
                            .is_some_and(|(selected, _)| std::rc::Rc::ptr_eq(selected, &watch))
                        {
                            return;
                        }
                        match watch.selected() {
                            Ok(Some(selected)) => {
                                if selected.is_open() {
                                    chat.set_chat(selected.clone(), cx);
                                    match watch.composer(&selected) {
                                        Ok(Some(draft)) => chat.received_draft(&draft, cx),
                                        Ok(None) => {}
                                        Err(error) => chat.say(&couldnt_call("load the draft", error), cx),
                                    }
                                } else if linked {
                                    chat.reopen(id.clone(), cx);
                                }
                                linked = false;
                            }
                            Ok(None) => {}
                            Err(error) => chat.say(&couldnt_call("open the chat", error), cx),
                        }
                    });
                    if updated.is_err() || watch.changed().await.is_err() {
                        break;
                    }
                }
            }),
        ));
    }

    fn set_chat(&mut self, chat: Arc<SelectedChat>, cx: &mut Context<Self>) {
        if let Some(shown) = self.shown.as_mut().filter(|shown| shown.chat.id == chat.id) {
            if Arc::ptr_eq(&shown.chat, &chat) {
                return;
            }
            shown.chat = chat;
            shown.goal.sync(&self.feed.snapshot(), &shown.chat.controls, self.hub.round());
            self.showing_changed(cx);
            cx.notify();
        } else {
            self.over = Over::default();
            self.show(chat, cx);
        }
    }

    fn ensure_chat(&mut self, cx: &mut Context<Self>) {
        if self.reads.opening.is_some() {
            return;
        }
        let finding =
            self.hub.send(|api: ChatsClient| api.ensure_open(self.workspace.id.clone(), self.default_agent()));
        self.open_after(async move { edited(finding.await) }, "open a chat", cx);
    }

    fn new_chat_with(&mut self, agent: protocol::model::AgentKind, cx: &mut Context<Self>) {
        let request = client_core::new_chat_request(
            self.workspace.id.clone(),
            agent,
            self.shown.as_ref().map(|s| s.chat.controls.as_ref()),
        );
        self.open_after(self.hub.create_chat(request), "start a chat", cx);
    }

    pub(super) fn reopen(&mut self, id: ChatId, cx: &mut Context<Self>) {
        let reopening = self.hub.send(|api: ChatsClient| api.reopen(id.clone()));
        self.open_after(async move { edited(reopening.await).map(|()| id) }, "reopen the chat", cx);
    }

    fn open_after(
        &mut self,
        reply: impl Future<Output = Result<ChatId, client_core::ClientError>> + 'static,
        action: &'static str,
        cx: &mut Context<Self>,
    ) {
        self.reads.opening = Some(cx.spawn(async move |this, cx| {
            let result = reply.await;
            let _ = this.update(cx, |chat, cx| {
                chat.reads.opening = None;
                match result {
                    Ok(id) => chat.open_chat(&id, false, cx),
                    Err(e) => chat.say(&couldnt(action, &e), cx),
                }
            });
        }));
    }

    fn new_chat(&mut self, cx: &mut Context<Self>) {
        let shown = self
            .shown
            .as_ref()
            .map(|shown| shown.chat.controls.composer_selection().agent)
            .filter(|&kind| self.models.is_agent_available(kind, &self.workspace.provider));
        self.new_chat_with(shown.unwrap_or_else(|| self.default_agent()), cx);
    }
}
