use gpui_kit::assets::IconName as Lucide;
use gpui_kit::{AnyElement, App, SharedString, Window};
use protocol::model::{GithubAccount, GithubApp, GithubInstallation};

use super::super::account_row::{self, Detail, Picture, Row, Tone, failed_line};
use super::app_menu::{app_menu, installation_menu};
use super::git_page::COLUMNS;
use super::kept::Asked;
use super::words::Standing;
use super::{Drawing, app_words};

pub(super) fn installation_parts(
    drawing: &Drawing<'_>,
    account: &GithubAccount,
    installed: &GithubInstallation,
    standing: &Standing,
    tone: Tone,
    cx: &App,
) -> (Picture, Option<Detail>, Option<AnyElement>) {
    let detail = match standing.said() {
        Some(said) if !standing.works() => Detail::Said(said, tone),
        Some(_) | None => {
            let on = drawing.records.installed_on(account).map_or_else(String::new, |on| on.to_string());
            Detail::Said(app_words::installed_on(&on), Tone::Plain)
        }
    };
    (Picture::Mark(Lucide::Bot), Some(detail), installation_menu(drawing, account, installed, cx))
}

pub(super) fn not_installed(drawing: &Drawing<'_>, window: &Window, cx: &App) -> Vec<AnyElement> {
    let accounts = drawing.records.github_accounts();
    let installed = |app: &GithubApp| {
        accounts.iter().any(|account| account.installation.as_ref().is_some_and(|installed| installed.app == app.id))
    };
    drawing
        .records
        .github_apps()
        .iter()
        .filter(|app| !installed(app))
        .map(|app| app_row(drawing, app, window, cx))
        .collect()
}

fn app_row(drawing: &Drawing<'_>, app: &GithubApp, window: &Window, cx: &App) -> AnyElement {
    let id = SharedString::from(format!("git-app-{}", app.id));
    let failed = drawing.kept.read(cx).failed(&Asked::App(app.id)).map(|said| failed_line(&id, said, window, cx));
    let shown = Row {
        id,
        picture: Picture::Mark(Lucide::Bot),
        name: drawing.records.github_app_name(app),
        dim: false,
        default: false,
        how: Some(app_words::APP.into()),
        detail: Some(Detail::Said(app_words::NOT_INSTALLED.to_string(), Tone::Warning)),
        menu: Some(app_menu(drawing, app, cx)),
        card: None,
        under: failed.into_iter().collect(),
    };
    account_row::record(shown, COLUMNS, drawing.layout.compact, false, window, cx)
}
