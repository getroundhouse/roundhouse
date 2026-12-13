use std::sync::Arc;

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{Icon, IconName, h_flex};
use gpui_kit::{AnyElement, App, Image, IntoElement, ParentElement as _, Styled as _, Window, div, img};
use look::{IconSize, IconSizing as _, RowSize, Space, Type, Typeset as _};
use protocol::client::records::RepositoryStep;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Selection {
    Existing,
    Checked,
    Unchecked,
}

#[derive(Clone)]
pub(super) struct Row {
    pub id: String,
    pub name: String,
    pub place: String,
    pub linked: bool,
    pub selection: Selection,
    pub focused: bool,
    pub warning: bool,
}

impl Row {
    pub(super) fn draw(
        self,
        step: Option<&RepositoryStep>,
        picture: Option<Arc<Image>>,
        remove: Option<AnyElement>,
        window: &Window,
        cx: &App,
    ) -> look::ListRow {
        let colors = look::colors(cx);
        let first = remove.unwrap_or_else(|| match step {
            Some(RepositoryStep::Ready) => {
                Icon::new(Lucide::Check).sized(IconSize::Regular, window).text_color(colors.done).into_any_element()
            }
            Some(RepositoryStep::Checking | RepositoryStep::Cloning) => Icon::new(IconName::LoaderCircle)
                .sized(IconSize::Regular, window)
                .text_color(colors.text_muted)
                .into_any_element(),
            _ if self.selection == Selection::Existing => Icon::new(Lucide::Check)
                .sized(IconSize::Regular, window)
                .text_color(colors.text_muted)
                .into_any_element(),
            _ => look::checkbox(self.selection == Selection::Checked, window, cx),
        });
        let mut tooltip = self.place;
        let failure = if let Some(RepositoryStep::Failed { message }) = step {
            tooltip.clone_from(message);
            Some(Icon::new(IconName::CircleX).sized(IconSize::Regular, window).text_color(colors.error))
        } else {
            None
        };
        let mark = if self.linked {
            Some(Icon::new(Lucide::Github).sized(IconSize::Regular, window).text_color(colors.text_muted))
        } else if self.warning {
            if failure.is_none() {
                tooltip = format!(
                    "This repository has no remote address. Every workspace in this project needs access to the files on {}.",
                    crate::names::HERE
                );
            }
            Some(Icon::new(IconName::TriangleAlert).sized(IconSize::Regular, window).text_color(colors.warning))
        } else {
            None
        };
        let icon = if self.linked { Lucide::User } else { Lucide::Folder };
        let picture = match picture {
            Some(image) => img(image).size(IconSize::Large.size(window)).rounded_full().into_any_element(),
            None => Icon::new(icon).sized(IconSize::Large, window).text_color(colors.text_muted).into_any_element(),
        };
        look::list_row(self.id, RowSize::Regular).listed(self.name.clone()).chosen(self.focused).tooltip(tooltip).child(
            h_flex()
                .w_full()
                .gap(Space::Small)
                .items_center()
                .child(first)
                .child(picture)
                .child(div().flex_1().min_w_0().truncate().typeset(Type::Body, window).child(self.name))
                .children(failure)
                .children(mark)
                .into_any_element(),
        )
    }
}

pub(super) fn reading_more(window: &Window, cx: &App) -> AnyElement {
    look::list_row("github-repositories-more", RowSize::Regular)
        .child(
            div()
                .typeset(Type::Body, window)
                .text_color(look::colors(cx).text_muted)
                .child("Reading more…")
                .into_any_element(),
        )
        .into_any_element()
}
