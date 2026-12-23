use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, Div, InteractiveElement as _, IntoElement, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window,
};
use look::{Hand as _, IconSizing as _};

use super::super::field::labelled;
use super::gh_choice::{ChoosingPanel, offered};
use super::kept::{Kept, Panel};
use super::panel::{Closes, Framed, button, buttons, choice, choices, framed};
use super::token::TokenPanel;
use super::{Drawing, app_words, words};

const WHICH: &str = "https://getroundhouse.dev/docs/concepts/who-agents-are-on-github/";

const MAKE_A_TOKEN: &str = "https://github.com/settings/personal-access-tokens/new";

const AS_YOU: &str = "Agents act as you";

pub(super) fn choosing(
    drawing: &Drawing<'_>,
    panel: &Panel,
    choosing: &ChoosingPanel,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let off = !drawing.can_ask(cx);
    let connect = choosing.connect.status(cx);
    let gh = choosing.gh.as_ref().and_then(|gh| gh.read(cx).ready());
    let gh = gh.and_then(|gh| offered(gh, drawing.records)).map(|username| {
        let using = drawing.kept.clone();
        let act = button("git-use-gh", "Use current login", false, off || connect.is_waiting(), move |window, cx| {
            using.update(cx, |kept, cx| kept.use_gh(window, cx));
        });
        choice(Lucide::SquareTerminal, "Use gh's login", Some(AS_YOU), words::gh_choice_says(username), act, window, cx)
    });
    let ways = ways(drawing, off, window, cx);
    let offered = choices(gh.into_iter().chain(ways), cx);
    let body = v_flex().gap(look::Space::Small).child(h_flex().child(which(window, cx))).child(offered);
    let closes = cancels(drawing.kept);
    let framed_as = Framed {
        title: "Connect a GitHub account".into(),
        lead: "Who agents are on GitHub when they push, open pull requests and comment: you, or a GitHub App.".into(),
        body: Some(body.into_any_element()),
        refused: connect.failure().map(str::to_owned),
        buttons: buttons().child(closes.button("git-cancel", "Cancel", false)),
        closes,
    };
    framed(drawing, panel, framed_as, window, cx)
}

/// The ways that are always offered.
fn ways(drawing: &Drawing<'_>, off: bool, window: &Window, cx: &App) -> [Div; 3] {
    let (signing_in, pasting, making) = (drawing.kept.clone(), drawing.kept.clone(), drawing.kept.clone());
    let sign_in = button("git-sign-in", "Sign in", false, off, move |_, cx| {
        signing_in.update(cx, |kept, cx| kept.sign_in(None, cx));
    });
    let token = button("git-use-token", "Paste a token", false, off, move |window, cx| {
        pasting.update(cx, |kept, cx| kept.open_token(None, window, cx));
    });
    let name = app_words::default_name(drawing.records, drawing.github.and_then(|github| github.account.as_ref()));
    let app = button("git-make-app", "Create an app", false, off, move |window, cx| {
        making.update(cx, |kept, cx| kept.open_app(&name, window, cx));
    });
    [
        choice(
            Lucide::Github,
            "Sign in with GitHub",
            Some(AS_YOU),
            "Enter a code on GitHub, and the hub renews the login by itself. An organization that limits which apps \
             can reach it has to approve Roundhouse first.",
            sign_in,
            window,
            cx,
        ),
        choice(
            Lucide::KeyRound,
            "Use a token",
            Some(AS_YOU),
            "A fine-grained one reaches only the repositories you choose, of one owner, and ends when you say. A \
             classic one reaches everything you can.",
            token,
            window,
            cx,
        ),
        choice(
            Lucide::Bot,
            "Create a GitHub App",
            Some("Agents act as its bot"),
            app_words::CHOICE_SAYS,
            app,
            window,
            cx,
        ),
    ]
}

fn which(window: &Window, cx: &App) -> impl IntoElement {
    h_flex()
        .id("git-which")
        .hand()
        .gap(look::Space::XSmall)
        .text_color(look::colors(cx).link)
        .child("Which should I choose?")
        .child(Icon::new(Lucide::ArrowUpRight).sized(look::IconSize::Regular, window))
        .on_click(|_, _, cx| cx.open_url(WHICH))
        .test_support()
}

pub(super) fn token(drawing: &Drawing<'_>, panel: &Panel, token: &TokenPanel, window: &Window, cx: &App) -> AnyElement {
    let (title, lead, act): (SharedString, SharedString, _) = match &token.renewing {
        None => (
            "Use a token".into(),
            "Make a token on GitHub for the repositories agents should reach, and paste it here.".into(),
            "Connect",
        ),
        Some(renewing) if renewing.held => (
            format!("Renew {}", renewing.name).into(),
            format!("Paste a new token made as {} on GitHub. It takes the old one's place.", renewing.name).into(),
            "Renew",
        ),
        Some(renewing) => (
            format!("Connect {} again", renewing.name).into(),
            format!("Paste a token made as {} on GitHub, so the hub holds a login for it again.", renewing.name).into(),
            "Connect",
        ),
    };
    let make =
        look::button("git-make-token", look::ButtonKind::Outlined, look::ControlSize::Regular, "Make one on GitHub")
            .icon(Lucide::ExternalLink)
            .on_click(|_, _, cx| cx.open_url(MAKE_A_TOKEN));
    let field = labelled("Token", "git-token", &token.token.input, "Only the hub keeps it.", window, cx);
    let connecting = drawing.kept.clone();
    let connect = button("git-panel-connect", act, true, !drawing.kept.read(cx).can_connect(cx), move |window, cx| {
        connecting.update(cx, |kept, cx| kept.connect(window, cx));
    });
    let closes = cancels(drawing.kept);
    let framed_as = Framed {
        title,
        lead,
        body: Some(v_flex().gap(look::Space::Large).child(h_flex().child(make)).child(field).into_any_element()),
        refused: token.refused.clone(),
        buttons: buttons().child(closes.button("git-cancel", "Cancel", false)).child(connect),
        closes,
    };
    framed(drawing, panel, framed_as, window, cx)
}

fn cancels(kept: &gpui_kit::Entity<Kept>) -> Closes {
    let kept = kept.clone();
    Closes::new(move |window: &mut Window, cx| kept.update(cx, |kept, cx| kept.put_away_panel(window, cx)))
}
