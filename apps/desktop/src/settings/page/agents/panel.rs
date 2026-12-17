use gpui_kit::base::ElementExt as _;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, Div, InteractiveElement as _, IntoElement, ParentElement as _, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, div,
};
use look::{Shaped as _, Typeset as _};

use super::super::field::{FIELDS_WIDTH, labelled as field};
use super::super::panel::{Closes, button, buttons as buttons_row};
use super::kept::{Form, Panel, To};
use super::{Drawing, words};

pub(super) fn panel(drawing: &Drawing<'_>, panel: &Panel, window: &Window, cx: &App) -> AnyElement {
    let (kept, scroll) = (drawing.kept.clone(), drawing.scroll.clone());
    let cancel = drawing.kept.clone();
    let closes = Closes::new(move |window, cx| cancel.update(cx, |kept, cx| kept.cancel(window, cx)));
    drawing.open_panel.drawn(&closes);
    let form = match &panel.form {
        Form::Paste { .. } => paste(drawing, panel, &closes, window, cx),
        Form::ChatGpt(sign_in) => {
            let (close, proceed) = (drawing.kept.clone(), drawing.kept.clone());
            client_ui::chatgpt::panel(
                sign_in.view(&panel.to),
                panel.refused.clone(),
                drawing.kept.read(cx).can_ask(),
                move |window, cx| close.update(cx, |kept, cx| kept.cancel(window, cx)),
                move |_, cx| proceed.update(cx, super::kept::Kept::sign_in),
                cx,
            )
        }
    };
    div()
        .id("accounts-panel")
        .track_focus(&panel.focus)
        .relative()
        .child(form)
        .on_prepaint(move |bounds, window, cx| kept.update(cx, |kept, _| kept.laid_out(bounds, &scroll, window)))
        .test_support()
        .into_any_element()
}

fn paste(drawing: &Drawing<'_>, panel: &Panel, closes: &Closes, window: &Window, cx: &App) -> AnyElement {
    let Form::Paste { token, name, .. } = &panel.form else { unreachable!() };
    let colors = look::colors(cx);
    let agent = drawing.agents.of(panel.agent);
    let login = agent.and_then(|agent| agent.login.as_ref());
    let lasting = login.and_then(|login| login.lasts_ms).and_then(words::lasting);
    let said = Said::of(&panel.to, agent.map(|agent| agent.name.as_str()), lasting.as_deref());
    let token =
        field("Token", "accounts-token", &token.input, "Paste what it prints. Only the hub keeps it.", window, cx);
    let name = name.as_ref().map(|name| {
        field(
            "Name",
            "accounts-name",
            &name.input,
            "So you can tell it from the others. A chat under it shows this name.",
            window,
            cx,
        )
    });
    let refused = panel.refused.clone().map(|refused| {
        let refused = SharedString::from(refused);
        let said = div().id("accounts-refused").role(Role::Alert).aria_label(refused.clone());
        said.typeset(look::Type::Body, window).text_color(colors.error).child(refused).test_support()
    });
    let heading = v_flex()
        .gap(look::Space::XSmall)
        .child(div().emphasis().child(said.title))
        .child(div().text_color(colors.text_muted).child(said.lead));
    v_flex()
        .w_full()
        .max_w(FIELDS_WIDTH)
        .gap(look::Space::Large)
        .typeset(look::Type::Body, window)
        .text_color(colors.text)
        .child(heading)
        .children(login.map(|login| command(&login.made_with, window, cx)))
        .child(token)
        .children(name)
        .children(refused)
        .child(buttons(drawing, said.act, closes, cx))
        .into_any_element()
}

struct Said {
    title: String,
    lead: String,
    act: &'static str,
}

impl Said {
    fn of(to: &To, called: Option<&str>, lasting: Option<&str>) -> Said {
        let lasting = lasting.map_or_default(|lasting| format!(", which lasts {lasting}"));
        let run = "Run this in a terminal, and sign in";
        match to {
            To::New => Said {
                title: "Connect an account".to_string(),
                lead: format!(
                    "{run} when it asks. It prints a token for {}{lasting}. Roundhouse never runs it, and never sees \
                     your sign-in.",
                    called.unwrap_or("the agent")
                ),
                act: "Connect",
            },
            To::Account { name, held: true, .. } => Said {
                title: format!("Renew {name}"),
                lead: format!(
                    "{run} to the same account when it asks. Its new token takes the old one's place, so {name} keeps \
                     its limits and its chats."
                ),
                act: "Renew",
            },
            To::Account { name, held: false, .. } => Said {
                title: format!("Connect {name} again"),
                lead: format!("{run} to the same account when it asks, so {name} keeps its limits and its chats."),
                act: "Connect",
            },
        }
    }
}

fn command(made_with: &str, window: &Window, cx: &App) -> Div {
    let colors = look::colors(cx);
    h_flex()
        .w_full()
        .pl(look::Space::Medium)
        .pr(look::Space::XSmall)
        .py(look::Space::XSmall)
        .gap(look::Space::Small)
        .corners(look::Corner::Control)
        .border(look::EDGE)
        .border_color(colors.edge)
        .bg(colors.inset)
        .typeset_code(window, cx)
        .child(div().text_color(colors.text_faint).child("$"))
        .child(div().flex_1().min_w_0().truncate().child(made_with.to_string()))
        .child(look::copy_button("accounts-copy-command", made_with.to_string(), "Copy command", window, cx))
}

fn buttons(drawing: &Drawing<'_>, act: &'static str, closes: &Closes, cx: &App) -> Div {
    let (off, kept) = (!drawing.kept.read(cx).can_connect(cx), drawing.kept.clone());
    let connect = button("accounts-panel-connect", act, true, off, move |window, cx| {
        kept.update(cx, |kept, cx| kept.connect(window, cx));
    });
    buttons_row().child(closes.button("accounts-cancel", "Cancel", false)).child(connect)
}
