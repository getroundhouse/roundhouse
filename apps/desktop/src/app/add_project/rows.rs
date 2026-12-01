//! A repository the hub's GitHub accounts can see, as a row of the dialog's list, and the row saying more are being
//! read.

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{Icon, h_flex};
use gpui_kit::{AnyElement, App, IntoElement, ParentElement as _, Styled as _, div};
use look::{IconSize, IconSizing as _, RowSize, Space, Type, Typeset as _};
use protocol::client::github_repositories::GithubRepositorySeen;

/// `seen`'s row: GitHub's mark, its owner and name, whether it's private, and `who` can see it, chosen as `chosen`
/// says.
pub(super) fn row(seen: &GithubRepositorySeen, who: &str, chosen: bool, cx: &App) -> look::ListRow {
    let colors = look::colors(cx);
    let detail = if seen.private { format!("Private · {who}") } else { who.to_owned() };
    look::list_row(format!("github-repository-{}", seen.id), RowSize::Regular)
        .listed(format!("{}, {detail}", seen.repository))
        .chosen(chosen)
        .child(
            h_flex()
                .w_full()
                .gap(Space::Small)
                .items_center()
                .child(Icon::new(Lucide::Github).sized(IconSize::Small).text_color(colors.text_muted))
                .child(div().flex_1().min_w_0().truncate().typeset(Type::Body).child(seen.repository.to_string()))
                .child(div().flex_none().typeset(Type::Detail).text_color(colors.text_faint).child(detail))
                .into_any_element(),
        )
}

/// The row after the last read, while the hub has more, which reading the next page replaces.
pub(super) fn reading_more(cx: &App) -> AnyElement {
    look::list_row("github-repositories-more", RowSize::Regular)
        .child(
            div().typeset(Type::Body).text_color(look::colors(cx).text_muted).child("Reading more…").into_any_element(),
        )
        .into_any_element()
}
