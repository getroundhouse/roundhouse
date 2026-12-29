use std::rc::Rc;

use client_core::marking::Mark;
use client_core::restarting::Restarting;
use client_ui::use_subscription;
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::base::Tabs;
use gpui_kit::component::{IconName, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Anchor, AnyElement, App, Context, ElementId, InteractiveElement, IntoElement, ParentElement, Render,
    StatefulInteractiveElement, Styled, TestSupportExt as _, Window, div, px,
};
use look::{InRegion as _, LineText, Region, Typeset as _};
use protocol::client::providers::{Configurations, ProvidersClient};
use protocol::model::{Session, SessionStatus};

use super::{Opened, PaneEvent, Showing, WorkspacePane, pushing, tab, workspace_card};
use crate::sides::{self, AtTheTop, Side, Sidebar};
use crate::{NewChat, NewTerminal, ToggleDiff, prompt_cache, warnings};

/// The label of the button that opens a new chat or terminal, for whoever can't see it, and in its tooltip.
const NEW_TAB_LABEL: &str = "New chat or terminal";

impl WorkspacePane {
    fn chat_tab(&self, session: &Session, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let muted = look::colors(cx).text_muted;
        let title = session.label().to_string();
        let selected = self.active.as_ref() == Some(&session.id) && self.showing() == Showing::Chat;
        let unread = self.shows_unread(session);
        let needs_a_look = unread || client_core::marking::waiting_on_you([session]);
        let mark = client_ui::chat_signal(session);
        let expiring = prompt_cache::expiring_in_ms(self.shown.all(), session, look::now_ms(cx))
            .map(|left_ms| prompt_cache::clock(format!("tab-cache-{}", session.id), left_ms, muted, window));
        let (to_show, to_close) = (session.id.clone(), session.id.clone());
        let close_id = ElementId::Name(format!("close-chat-{}", session.id).into());
        let close = tab::close_button(close_id, "Close chat", cx, move |t, window, cx| {
            t.close_chat(to_close.clone(), window, cx);
        });
        let menu = Self::tab_menu(session, unread, cx);
        // The open chat shows in its underline, so moving between chats doesn't change how their titles look.
        let tab = look::tab(format!("chat-{}", session.id), title, look::TabWidth::Even)
            .mark(look::chat_mark(mark, look::Size::Inline, cx))
            .when_some(expiring, look::Tab::after)
            .needs_a_look(needs_a_look)
            .showing(selected)
            .closes(close)
            .on_click(cx.listener(move |t, _, _, cx| t.activate(to_show.clone(), cx)))
            .right_click_menu(menu);
        match self.chats.get(&session.id).and_then(|chat| chat.transcript.as_ref()) {
            Some((view, _)) => {
                view.read(cx).connection_tab(tab, selected, &self.chat_scroll, sides::between(window, cx))
            }
            None => tab.into_any_element(),
        }
    }

    fn tab_menu(
        session: &Session,
        unread: bool,
        cx: &mut Context<Self>,
    ) -> impl Fn(look::Menu, &mut Window, &mut App) -> look::Menu + 'static {
        let marking = if unread { Some(Mark::Read) } else { session.has_reply().then_some(Mark::Unread) };
        // Renaming a chat with no title starts from nothing, so pressing Return doesn't make "Untitled" a title typed
        // by hand, which no generated one would ever replace.
        let title = session.title.as_deref().unwrap_or_default().to_string();
        let run = session.agent_capabilities.as_ref().map(|agent| agent.run);
        let (this, session) = (cx.weak_entity(), session.clone());
        let (to_mark, to_restart, id) = (this.clone(), this.clone(), session.id.clone());
        let marking = marking.map(|marking| {
            let mark: client_ui::Choose = Rc::new(move |_, cx| {
                let _ = to_mark.update(cx, |t, cx| t.mark(&session, marking, cx));
            });
            (marking, mark)
        });
        let to_rename = id.clone();
        let shared = client_ui::marking_and_renaming(
            marking,
            Rc::new(move |window, cx| {
                let _ = this.update(cx, |t, cx| t.start_renaming_chat(to_rename.clone(), &title, window, cx));
            }),
        );
        move |menu, window, cx| {
            let menu = shared(menu, window, cx);
            let Some(run) = run else { return menu };
            let (this, id) = (to_restart.clone(), id.clone());
            menu.row(look::menu_row("Restart agent").icon(Lucide::RotateCcw).on_choose(move |window, cx| {
                let (id, why) = (id.clone(), Restarting::TheAgent);
                let _ = this.update(cx, |t, cx| t.restart_agent(id, run, why, false, window, cx));
            }))
        }
    }

    /// The tabs that are replaced rather than added to go at the far left, as such tabs usually are.
    fn tab_row(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut tabs: Vec<AnyElement> = self.file_tab_element(window, cx).into_iter().collect();
        tabs.extend(self.subagent_tab_element(window, cx));
        tabs.extend(self.proposal_tab_element(window, cx));
        for session in self.open_sessions() {
            tabs.push(self.chat_tab(session, window, cx));
        }
        tabs.extend(self.terminal_tabs(window, cx));
        let closed = self.closed_chats(window, cx);
        look::bar(look::BarKind::Tabs, look::BarSize::Regular)
            .region(Region::TabBar)
            .child(
                Tabs::new("chat-tabs")
                    .flex()
                    .h_full()
                    .min_w_0()
                    .overflow_x_scroll()
                    .track_scroll(&self.chat_scroll)
                    .children(tabs),
            )
            .child(div().flex_none().opacity(self.arrival.value(cx)).child(self.new_tab_menu(cx)))
            .when_some(closed, look::Bar::end)
    }

    /// New chat and New terminal are the app's actions, so each shows its key and does what its key does.
    fn new_tab_menu(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let records = self.records.snapshot();
        let agents: Vec<_> = self
            .model_lookup
            .agents_to_choose(&self.workspace().provider, records.agents())
            .into_iter()
            .map(|a| (a.kind, a.name))
            .collect();
        let this = cx.weak_entity();
        look::icon_button("new-tab", look::ButtonKind::Borderless, look::ControlSize::Regular, IconName::Plus)
            .accessibility_label(NEW_TAB_LABEL)
            .tooltip(NEW_TAB_LABEL)
            .menu(Anchor::TopLeft, move |mut menu: look::Menu, _, _| {
                let chat = |label: String| look::menu_row(label).icon(Lucide::MessageSquarePlus);
                if agents.is_empty() {
                    menu = menu.row(chat("New chat".into()).key(Box::new(NewChat)));
                } else {
                    for (kind, name) in &agents {
                        let (kind, this) = (*kind, this.clone());
                        menu = menu.row(chat(format!("New {name} chat")).on_choose(move |_, cx| {
                            let _ = this.update(cx, |t, cx| t.new_chat_with(kind, cx));
                        }));
                    }
                }
                menu.row(look::menu_row("New terminal").icon(Lucide::Terminal).key(Box::new(NewTerminal)))
            })
    }

    /// While the sidebar is hidden, it shows the pull request's number and its bar's action instead.
    fn header(
        &self,
        sidebar: Sidebar,
        providers: Option<&Configurations>,
        line_text: &LineText,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let clear = sides::clearance(AtTheTop::Header, window, cx);
        let push = self.shown.github_reach(providers).and_then(pushing::said);
        let warning = if push.is_some() { client_ui::push_width(window, cx) } else { px(0.0) };
        let room = sides::between(window, cx) - clear.start - clear.end - warning;
        let controls = match sidebar {
            // With the window buttons here as well, the action stays in the changes sidebar.
            Sidebar::Hidden if room < px(360.0) => None,
            Sidebar::Open => None,
            Sidebar::Hidden => {
                let on_action = cx.listener(|t, action, _, cx| t.act(*action, cx));
                let doing = client_core::moving::doing(self.workspace().status);
                let busy = self.workspace_change.status(cx).is_waiting();
                crate::pull_request::controls(&self.pull_request(), busy, doing, on_action, window, cx)
            }
        };
        let compact = room < px(480.0) || (controls.is_some() && room < px(640.0));
        look::bar(look::BarKind::Words, look::BarSize::Regular)
            .region(Region::Header)
            .clear(clear.start, clear.end)
            .child(self.heading(line_text, compact, providers, push, window, cx))
            .children(controls)
            .child(
                look::icon_button(
                    "toggle-diff",
                    look::ButtonKind::Borderless,
                    look::ControlSize::Regular,
                    IconName::PanelRight,
                )
                .tooltip_with_action(
                    match sidebar {
                        Sidebar::Open => "Hide diff",
                        Sidebar::Hidden => "Show diff",
                    },
                    &ToggleDiff,
                    None,
                )
                .on_click(cx.listener(|t, _, _, cx| t.toggle_changes(cx))),
            )
    }

    /// The branch and where it started are set on the title's baseline, rather than centred, which would leave them
    /// sitting higher, since they're smaller and the branch is in the code font.
    fn heading(
        &self,
        line_text: &LineText,
        compact: bool,
        providers: Option<&Configurations>,
        push: Option<pushing::Said>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let colors = look::colors(cx);
        let (muted, faint) = (colors.text_muted, colors.text_faint);
        let LineText { body, detail, code } = line_text;
        let words = || div().min_w_0().overflow_hidden().text_ellipsis();
        let title = self.workspace().label().to_string();
        let title = words().id("workspace-title").role(gpui_kit::Role::Heading).aria_label(title.clone()).child(title);
        let title = body.set(title).emphasis().test_support();
        let blocked = push.is_some();
        let warning = self.warning(push);
        let title = if blocked {
            client_ui::push_title(title, window, cx).into_any_element()
        } else if warning.is_none() {
            title.into_any_element()
        } else {
            h_flex().min_w_0().gap(look::Space::Small).child(title).child(warnings::sign(window, cx)).into_any_element()
        };
        let this = cx.weak_entity();
        let open_git: warnings::OpenGit = Rc::new(move |_, cx| {
            let _ = this.update(cx, |_, cx| cx.emit(PaneEvent::OpenGit));
        });
        let said = workspace_card::Said::of(
            self.shown.all(),
            providers,
            self.workspace(),
            &self.linked.hub_version(),
            self.linked.on_this_machine(),
            warning,
        );
        let records = self.shown.all();
        let repository = self
            .workspace()
            .repository_id
            .as_ref()
            .and_then(|id| records.repository(id))
            .map(|r| records.repository_label(r).to_owned())
            .or_else(|| records.project(&self.workspace().project_id).map(|p| p.name.clone()));
        let branch = &self.workspace().branch;
        let base = self.workspace().base_ref.as_deref().unwrap_or("?");
        let location = compact.then(|| format!("{} / {branch} from {base}", repository.as_deref().unwrap_or("?")));
        let title = workspace_card::card(title, said, location, open_git);
        let heading = h_flex()
            .flex_1()
            .min_w_0()
            .gap(look::Space::Small)
            .overflow_hidden()
            .whitespace_nowrap()
            .child(title)
            .child(div().flex_none().child(self.regenerate_title_button(cx)));
        if compact {
            return heading;
        }
        heading
            .child(body.set(div().flex_none().text_color(faint).child("/")))
            .children(repository.map(|name| body.set(words().text_color(muted).child(name))))
            .child(body.set(div().flex_none().text_color(faint).child("/")))
            .child(code.set(words().text_color(muted).child(branch.to_string())))
            .child(detail.set(words().text_color(faint).child(format!("from {base}"))))
    }

    /// Greyed out until there's a title, which the first prompt gives. A workspace renamed by hand before that has
    /// nothing to make another from, and the hub says so.
    fn regenerate_title_button(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let id = self.workspace().id.clone();
        let waiting = self.retitling.status(cx).is_waiting();
        look::icon_button(
            "regenerate-title",
            look::ButtonKind::Quiet,
            look::ControlSize::Regular,
            Lucide::PencilSparkles,
        )
        .tooltip("Regenerate title")
        .waiting(waiting)
        .off(!waiting && self.workspace().title.is_none())
        .on_click(cx.listener(move |_, _, _, cx| cx.emit(PaneEvent::RegenerateTitle(id.clone()))))
    }
}

impl Render for WorkspacePane {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(start) = &self.start {
            return h_flex().size_full().child(start.page.clone());
        }
        self.keep_focus_drawn(window, cx);
        self.watch_usage(cx);
        let line_text = LineText::new(window, cx);
        let changes = self.changes_sidebar(&line_text, window, cx);
        // By what's chosen, from the moment it is, rather than by how far the sidebar has slid. Hidden while there's no
        // diff yet, so the header shows the pull request meanwhile.
        let sidebar = if self.diff.is_some() { Side::Right.state(cx) } else { Sidebar::Hidden };
        // Local has a fixed label. Its choice of GitHub login is in the hub settings.
        let providers = if self.workspace().provider.is_local() {
            None
        } else {
            let key = format!("provider-list-{}", cx.entity_id());
            let api: ProvidersClient = self.linked.client();
            use_subscription(key, api.configurations(), window, cx).configurations(self.shown.all()).ok().flatten()
        };
        let providers = providers.as_ref().map(|list| list.value.as_ref());
        let arrival = self.arrival.draw(window, cx);
        let header = self.header(sidebar, providers, &line_text, window, cx);
        let header = div().w_full().flex_none().opacity(arrival).child(header);
        let tabs = self.tab_row(window, cx).into_any_element();
        let tab =
            self.diff.as_ref().filter(|_| self.showing() == Showing::File).map(|diff| match self.file_tab_opened() {
                Some(Opened::File) => {
                    if diff.viewer.read(cx).outside() {
                        let name = crate::names::runs_on(providers, self.workspace(), &self.hub_machine);
                        diff.viewer.update(cx, |view, cx| view.set_machine(name, cx));
                    }
                    diff.viewer.clone().into_any_element()
                }
                Some(Opened::Diff { .. }) | None => diff.file.clone().into_any_element(),
            });
        let showing = match tab {
            Some(tab) => div().region(Region::OpenFile).flex_1().min_h_0().w_full().child(tab).into_any_element(),
            None if self.showing() == Showing::Subagent => self.subagent_view(window, cx),
            None if self.showing() == Showing::Proposal => self.proposal_view(window, cx),
            None => match self.terminal_view() {
                Some(terminal) => terminal,
                None => self.chat(window, cx),
            },
        };
        h_flex()
            .size_full()
            .child(v_flex().flex_1().min_w_0().h_full().child(header).child(tabs).child(showing))
            .children(changes)
    }
}

impl WorkspacePane {
    fn chat(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let colors = look::colors(cx);
        let (muted, faint) = (colors.text_muted, colors.text_faint);
        // A chat that needs an account says so in its card.
        let interrupted = self.session().is_some_and(|s| s.status == SessionStatus::Interrupted && !s.needs_an_account);
        let cache_expired =
            self.session().and_then(|s| prompt_cache::expired_line(self.shown.all(), s, look::now_ms(cx)));
        let account_wait = self.account_wait(window, cx);
        let composer = self.composer_row(window, cx).into_any_element();
        let transcript = self.transcript();
        if let Some(chat) = &transcript {
            self.sync_setup(chat, cx);
        }
        let chat = v_flex()
            .flex_1()
            .min_h_0()
            .w_full()
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .when_some(transcript, |d, t| d.child(client_transcript::Transcript::drawn(&t, cx))),
            )
            .children(account_wait)
            .when(interrupted, |d| {
                d.child(
                    client_transcript::in_column(
                        "The agent stopped before it finished. Send a message to pick up where it left off.",
                    )
                    .flex_none()
                    .py(look::Space::XSmall)
                    .typeset(look::Type::Detail, window)
                    .text_color(muted),
                )
            })
            .when_some(cache_expired, |d, said| {
                let clock = look::cache_mark(look::CacheMark::Clock, faint);
                let line = h_flex().gap(look::Space::Small).child(clock).child(said);
                d.child(
                    client_transcript::in_column(line)
                        .flex_none()
                        .py(look::Space::XSmall)
                        .typeset(look::Type::Detail, window)
                        .text_color(muted),
                )
            })
            .children(self.first_issue(window, cx))
            .child(composer);
        Self::with_chat_keys(chat, cx).into_any_element()
    }
}
