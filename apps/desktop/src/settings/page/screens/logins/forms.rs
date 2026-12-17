use client_ui::chatgpt;
use gpui_kit::component::input::InputState;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{
    App, Div, Entity, InteractiveElement as _, ParentElement as _, Styled as _, TestSupportExt as _, Window, div,
};
use look::{ButtonKind, ControlSize, Space, Typeset as _};
use protocol::model::{Account, Reserve};

use super::super::super::{agents, field};
use super::accounts::List;
use super::navigation::click;
use super::{AgentAction, Agents, words};

#[derive(Clone, Copy)]
pub enum AccountForm<'a> {
    Token { token: &'a Entity<InputState>, name: Option<&'a Entity<InputState>> },
    ChatGpt(chatgpt::Panel<'a>),
    Reserve(Option<Reserve>),
}

impl AccountForm<'_> {
    pub(super) fn heading(&self, account: Option<&Account>) -> &'static str {
        match self {
            Self::Token { .. } => match account {
                Some(a) if a.held_login.is_some() => "Renew token",
                Some(_) => "Reconnect account",
                None => "Connect a Claude Code account",
            },
            Self::Reserve(_) => "Reserve usage",
            Self::ChatGpt(panel) => match panel {
                chatgpt::Panel::Waiting => "Finish signing in with ChatGPT",
                chatgpt::Panel::Confirm(_) => "ChatGPT account connected",
                chatgpt::Panel::Renew(_) => "Renew with ChatGPT",
                chatgpt::Panel::Connect | chatgpt::Panel::Declined => "Connect a ChatGPT account",
            },
        }
    }
}

impl Agents<'_> {
    pub(super) fn form(
        &self,
        list: &List<'_>,
        account: Option<&Account>,
        form: AccountForm<'_>,
        window: &Window,
        cx: &App,
    ) -> Div {
        let mut body = v_flex().w_full().max_w(field::FIELDS_WIDTH).gap(Space::Large);
        match form {
            AccountForm::ChatGpt(panel) => self.chatgpt(panel, cx),
            AccountForm::Reserve(value) => account.map_or_else(v_flex, |a| self.reserve(a, value, window, cx)),
            AccountForm::Token { token, name } => {
                let login = list.agent.login.as_ref();
                let lasting = login
                    .and_then(|l| l.lasts_ms)
                    .and_then(words::lasting)
                    .map_or_else(String::new, |duration| format!(" that lasts {duration}"));
                let lead=account.map_or_else(||format!("Run this command in a terminal and sign in. You’ll get a token{lasting}. Roundhouse never sees your sign-in."),
                    |a|format!("Run this command in a terminal and sign in to the same account. Your chats and limits stay with {}.",crate::names::called(self.records,a)));
                let label = if name.is_some() { "Token" } else { "New token" };
                let token_field = field::labelled(
                    label,
                    "accounts-token",
                    token,
                    "Paste the token from your terminal. Only the hub keeps it.",
                    window,
                    cx,
                );
                body = body
                    .child(div().text_color(look::colors(cx).text_muted).child(lead))
                    .children(login.map(|l| agents::command(&l.made_with, window, cx)))
                    .child(token_field)
                    .children(name.map(|n| {
                        field::labelled(
                            "Name",
                            "accounts-name",
                            n,
                            "Chats show this name when they use the account.",
                            window,
                            cx,
                        )
                    }));
                let empty = token.read(cx).value().trim().is_empty()
                    || name.is_some_and(|n| n.read(cx).value().trim().is_empty());
                let label = if account.is_some_and(|a| a.held_login.is_some()) { "Renew" } else { "Connect" };
                body.child(self.buttons(label, empty))
            }
        }
    }

    fn chatgpt(&self, panel: chatgpt::Panel<'_>, cx: &App) -> Div {
        let lead = match panel {
            chatgpt::Panel::Connect | chatgpt::Panel::Declined => {
                "Sign in with ChatGPT in your browser. Choose the account and workspace whose plan Codex should use."
                    .into()
            }
            chatgpt::Panel::Waiting => {
                "In your browser, choose an account and workspace, then allow Roundhouse to use your plan.".into()
            }
            chatgpt::Panel::Confirm(name) => format!("Codex can now use the plan or credits for {name}."),
            chatgpt::Panel::Renew(_) => {
                "To renew, sign in to the same ChatGPT account and workspace. Your chats will stay connected.".into()
            }
        };
        let (close, submit) = (self.handle.clone(), self.handle.clone());
        let buttons = chatgpt::sign_in_buttons(
            panel,
            !self.disabled,
            move |window, cx| close(AgentAction::Cancel, window, cx),
            move |window, cx| submit(AgentAction::Submit, window, cx),
        );
        let colors = look::colors(cx);
        v_flex()
            .gap(Space::Large)
            .max_w(field::FIELDS_WIDTH)
            .child(div().text_color(colors.text_muted).child(lead))
            .children(matches!(panel, chatgpt::Panel::Declined).then(|| {
                div()
                    .id("plan-refused")
                    .test_support()
                    .text_color(colors.error)
                    .child("ChatGPT didn’t grant access to your plan. Try again and allow access.")
            }))
            .child(buttons)
    }

    fn reserve(&self, account: &Account, value: Option<Reserve>, window: &Window, cx: &App) -> Div {
        let name = crate::names::called(self.records, account);
        let colors = look::colors(cx);
        let mut switch = look::switch(look::SwitchKind::Tracked);
        for (option, label) in agents::CHOICES {
            let action = self.handle.clone();
            let id = gpui_kit::SharedString::from(format!("reserve-{}", option.map_or(0, Reserve::percent)));
            switch = switch.words(id, label, option == value, move |window, cx| {
                action(AgentAction::PreviewReserve(option), window, cx);
            });
        }
        let lead =
            format!("Set aside part of {name}’s weekly limit for existing chats and chats you start on it yourself.");
        v_flex()
            .gap(Space::Large)
            .max_w(field::FIELDS_WIDTH)
            .child(div().text_color(colors.text_muted).child(lead))
            .child(
                v_flex()
                    .gap(Space::Small)
                    .child(div().emphasis().child("Weekly reserve"))
                    .child(h_flex().child(switch))
                    .child(
                        div()
                            .typeset(look::Type::Detail, window)
                            .text_color(colors.text_faint)
                            .child(agents::says(value)),
                    ),
            )
            .children(agents::week(self.records, account, value, self.now_ms, window, cx))
            .child(self.buttons("Save", false))
    }

    fn buttons(&self, label: &'static str, off: bool) -> Div {
        h_flex()
            .justify_end()
            .gap(Space::Small)
            .child(
                look::button("cancel", ButtonKind::Outlined, ControlSize::Regular, "Cancel")
                    .on_click(click(&self.handle, AgentAction::Cancel)),
            )
            .child(
                look::button("submit", ButtonKind::Main, ControlSize::Regular, label)
                    .off(self.disabled || off)
                    .on_click(click(&self.handle, AgentAction::Submit)),
            )
    }
}
