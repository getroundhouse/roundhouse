use std::ops::Range;

use client_ui::diff::layout::{Band, Fold, STEP};
use gpui_kit::component::{Icon, IconName, h_flex};
use gpui_kit::{
    AnyElement, App, InteractiveElement as _, IntoElement as _, ParentElement as _, Pixels, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, WeakEntity, Window, div,
};
use look::{IconSize, IconSizing as _, Type, Typeset as _};

use super::reader::Reader;

fn more(fold: &Fold) -> Range<u32> {
    if fold.top {
        fold.old.end.saturating_sub(STEP).max(fold.old.start)..fold.old.end
    } else {
        fold.old.start..fold.old.start.saturating_add(STEP).min(fold.old.end)
    }
}

pub(super) fn between(
    band: Option<&Band>,
    gutter: Pixels,
    reader: &WeakEntity<Reader>,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let Some(Band::Fold(fold)) = band else { return div().into_any_element() };
    let n = fold.old.len();
    let noun = if n == 1 { "line" } else { "lines" };
    let label = format!("{n} unchanged {noun}");
    let row = h_flex()
        .size_full()
        .bg(look::colors(cx).inset)
        .text_color(look::colors(cx).text_muted)
        .child(
            h_flex()
                .w(gutter)
                .justify_center()
                .children(fold.opens.then(|| Icon::new(IconName::ChevronsUpDown).sized(IconSize::Regular, window))),
        )
        .child(div().typeset(Type::Detail, window).child(label.clone()));
    if !fold.opens {
        return row.into_any_element();
    }
    let reader = reader.clone();
    let opens = more(fold);
    row.id(SharedString::from(format!("diff-fold-{}", fold.old.start)))
        .test_support()
        .role(Role::Button)
        .aria_label(format!("Show {label}"))
        .on_click(move |_, _, cx| {
            let _ = reader.update(cx, |reader, cx| reader.open(opens.clone(), cx));
        })
        .into_any_element()
}
