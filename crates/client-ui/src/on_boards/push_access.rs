//! A project’s GitHub account can be refused before anyone tries to push.

use gpui_kit::assets::IconName;
use gpui_kit::{App, Div, IntoElement as _, ParentElement as _, Styled as _, Window, div};
use look::on_boards::Undecided;
use look::{ButtonKind, ControlSize, Type, Typeset as _};

use super::workspace_popover::WorkspaceView;

#[derive(Clone, Copy)]
pub enum PushCase {
    Refused,
    Install,
    OtherOwner,
    NotFound,
    Token,
    Reinstall,
    Blocked,
    Unseen,
    Long,
}

pub fn push_access(case: PushCase) -> Undecided {
    Undecided::new(move |window, cx| {
        let warning = warning(case, window, cx);
        WorkspaceView::Station.card([warning.into_any_element()], window, cx)
    })
}

pub fn push_title(title: &'static str) -> Undecided {
    Undecided::new(move |window, cx| {
        let name = div()
            .min_w_0()
            .truncate()
            .typeset(Type::Body, window)
            .emphasis()
            .text_color(look::colors(cx).text)
            .child(title);
        crate::push_title(name, window, cx).w_full().into_any_element()
    })
}

fn warning(case: PushCase, window: &Window, cx: &App) -> Div {
    let (what, why) = case.words();
    let read = matches!(case, PushCase::Unseen).then(|| "GitHub can’t find railworks/roundhouse for ada. If railworks restricts access, approve Roundhouse for the organization.".to_string());
    let action = match case {
        PushCase::Install | PushCase::Reinstall => Some("Install on GitHub"),
        PushCase::Unseen => Some("Approve on GitHub"),
        PushCase::Refused
        | PushCase::OtherOwner
        | PushCase::Token
        | PushCase::NotFound
        | PushCase::Blocked
        | PushCase::Long => None,
    };
    let button =
        |id: &'static str, label: &'static str| look::button(id, ButtonKind::Borderless, ControlSize::Small, label);
    let settings = button("open-git", "Open Settings");
    let github = action.map(|label| button("github", label).icon(IconName::ExternalLink));
    crate::workspace_warning(what.into(), why.into(), read, github.into_iter().chain([settings]), window, cx)
}

impl PushCase {
    fn words(self) -> (&'static str, &'static str) {
        match self {
            Self::Unseen => (
                "ada can’t push to railworks/roundhouse",
                "GitHub denied write access. Ask railworks to grant access or choose another account for this project.",
            ),
            Self::Refused => (
                "ada can’t push to railworks/roundhouse",
                "GitHub denied write access. Ask railworks to grant access or approve Roundhouse, or choose another account for this project.",
            ),
            Self::Install => (
                "railworks-roundhouse[bot] can’t push to railworks/roundhouse",
                "GitHub denied write access. Give the app access to this repository or choose another account for this project.",
            ),
            Self::OtherOwner => (
                "depot-builds[bot] can’t push to railworks/roundhouse",
                "GitHub denied write access. The app is installed only on depot. Choose a GitHub account with access to railworks.",
            ),
            Self::NotFound => (
                "ada can’t push to railworks/roundhouse",
                "GitHub couldn’t find this repository for ada. Check where origin pushes, ask railworks for access or choose another account.",
            ),
            Self::Token => (
                "ada can’t push to railworks/roundhouse",
                "GitHub rejected the token. Reconnect ada or choose another account for this project.",
            ),
            Self::Reinstall => (
                "railworks-roundhouse[bot] can’t push to railworks/roundhouse",
                "GitHub rejected the app’s token. Reinstall it on railworks and reconnect it, or choose another account.",
            ),
            Self::Blocked => (
                "Push blocked for railworks/roundhouse",
                "This project has no GitHub account. Connect one in Settings.",
            ),
            Self::Long => (
                "railworks-release-automation[bot] can’t push to railworks-infrastructure/passenger-information-display-controller",
                "GitHub requires SAML single sign-on for this organization. Choose a GitHub account with access to this repository.",
            ),
        }
    }
}
