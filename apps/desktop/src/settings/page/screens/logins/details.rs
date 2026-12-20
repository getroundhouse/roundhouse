use gpui_kit::assets::IconName;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{
    App, Div, InteractiveElement as _, ParentElement as _, Styled as _, TestSupportExt as _, Window, div, px,
};
use look::{ButtonKind, ControlSize, Lined as _, Space, Type, Typeset as _};
use protocol::model::{Account, AgentKind};

use super::accounts::List;
use super::navigation::click;
use super::{AccountForm, AgentAction, AgentPage, Agents, Login, MachineLogin, layout, rows, words};

impl Agents<'_> {
    pub(super) fn detail(
        &self,
        list: &List<'_>,
        active: Option<&Login>,
        form: Option<AccountForm<'_>>,
        window: &Window,
        cx: &App,
    ) -> Div {
        if self.page == &AgentPage::Settings && list.has_settings() {
            return self.preferences(list, window, cx);
        }
        if self.page == &AgentPage::Connect {
            let Some(form) = form else { return div() };
            return v_flex()
                .gap(Space::Large)
                .child(layout::title(form.heading(None), window).flex_none())
                .child(self.form(list, None, form, window, cx));
        }
        if let Some(Login::Hub(id)) = active
            && let Some(&a) = list.hub.iter().find(|a| a.id == *id)
        {
            return self.hub_detail(list, a, form, window, cx);
        }
        if let Some(m) = list.machines.iter().find(|m| Some(&m.key()) == active) {
            return self.machine_detail(list, m, window, cx);
        }
        div()
    }

    fn machine_detail(&self, list: &List<'_>, m: &MachineLogin, window: &Window, cx: &App) -> Div {
        let label = layout::title(m.identity().to_owned(), window).truncate();
        let header = h_flex().gap(Space::Large).child(label).child("Machine login");
        let when = look::day_ago(m.last_seen_ms, self.now_ms, cx).map_or_else(String::new, |s| format!(" {s}"));
        let lead =
            format!("{} reported this login on {}{when}. Sign in or out on that machine.", list.agent.name, m.machine);
        let how = [m.plan.as_deref(), m.method.as_deref()]
            .into_iter()
            .flatten()
            .filter(|s| *s != m.identity())
            .collect::<Vec<_>>()
            .join(" · ");
        let note = div().text_color(look::colors(cx).text_muted);
        let head = v_flex()
            .gap(Space::Small)
            .child(header)
            .children((!how.is_empty()).then(|| div().text_color(look::colors(cx).text_muted).child(how)))
            .child(note.typeset(Type::Detail, window).child(lead));
        let account = m.account.as_ref().and_then(|id| self.records.accounts().find(|a| &a.id == id));
        v_flex()
            .gap(Space::XLarge)
            .child(head)
            .children(account.and_then(|a| self.usage(a, list.width < px(484.0), window, cx)))
    }

    fn hub_detail(
        &self,
        list: &List<'_>,
        a: &Account,
        form: Option<AccountForm<'_>>,
        window: &Window,
        cx: &App,
    ) -> Div {
        let status = self.status(a, cx);
        let plan = self.agent == AgentKind::Codex;
        let title = layout::title(crate::names::called(self.records, a), window).truncate();
        let mut head = h_flex().gap(Space::Large).child(title.id(format!("details-{}", a.id)).test_support());
        if !plan || list.width >= px(560.0) {
            head = head.child(status.detail_label(window, cx));
        }
        if form.is_none() {
            let label = if a.held_login.is_some() { "Renew" } else { "Reconnect" };
            head = head.child(
                look::button("renew", ButtonKind::Outlined, ControlSize::Regular, label)
                    .off(self.disabled)
                    .on_click(click(&self.handle, AgentAction::Renew(a.id.clone()))),
            );
        }
        let about = status.note.or_else(|| plan.then(|| "ChatGPT plan".into()));
        let notes =
            [about, words::last_used(a, self.now_ms, cx)].into_iter().flatten().collect::<Vec<_>>().join("  ·  ");
        let header = v_flex()
            .gap(Space::Small)
            .child(head)
            .children((!notes.is_empty()).then(|| div().text_color(look::colors(cx).text_muted).child(notes)));
        let mut body = v_flex().gap(Space::XLarge).child(header);
        if let Some(form) = form {
            let heading = div().typeset(Type::Heading, window).child(form.heading(Some(a)));
            let holder = v_flex().line_over(cx).pt(Space::XLarge).gap(Space::Medium).child(heading);
            return body.child(holder.child(self.form(list, Some(a), form, window, cx)));
        }
        let mut fields = v_flex().line_over(cx);
        if plan {
            let button = look::button("manage-plan", ButtonKind::Outlined, ControlSize::Regular, "Manage usage")
                .icon(IconName::ArrowUpRight)
                .on_click(|_, _, cx| cx.open_url("https://chatgpt.com/settings/usage"));
            fields =
                fields.child(rows::setting("Usage", "Check your plan and credits in ChatGPT.", button, window, cx));
        } else {
            body = body.children(self.usage(a, list.width < px(484.0), window, cx));
            let button = look::button("reserve", ButtonKind::Outlined, ControlSize::Regular, "Reserve usage")
                .off(self.disabled)
                .on_click(click(&self.handle, AgentAction::Reserve(a.id.clone())));
            fields = fields.child(rows::setting("Weekly reserve", self.reserve_note(a), button, window, cx));
        }
        if a.held_login.is_some() {
            let disconnect = look::button("disconnect", ButtonKind::Outlined, ControlSize::Regular, "Disconnect")
                .off(self.disabled)
                .on_click(click(&self.handle, AgentAction::Disconnect(a.id.clone())));
            fields = fields.child(rows::setting(
                "Disconnect account",
                "Remove this login from the hub.",
                disconnect,
                window,
                cx,
            ));
        }
        body.child(fields)
    }

    fn reserve_note(&self, a: &Account) -> String {
        let Some(reserve) = a.reserve else {
            return "Keep part of the week available when Automatic assigns new chats.".into();
        };
        let pct = reserve.percent();
        if self.records.account_limits(a).week(self.now_ms).is_some_and(|week| reserve.reached_at(week.left_percent()))
        {
            format!("Using the {pct}% reserved. Automatic won’t start new chats here.")
        } else {
            format!("{pct}% reserved. Automatic stops assigning new chats at {pct}% left.")
        }
    }
}
