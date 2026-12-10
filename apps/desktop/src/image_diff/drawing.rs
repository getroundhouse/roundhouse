//! Both sides are drawn at one scale, from their top left, so a pixel is in the same place in each, and an image that
//! grew looks bigger.

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Context, Div, InteractiveElement as _, IntoElement, ParentElement as _, Pixels, Render,
    SharedString, Styled as _, TestSupportExt as _, WeakEntity, Window, div, px,
};
use image_view::{PixelSize, Placed, fitted};
use look::{Lined as _, Shaped as _, Typeset as _};

use super::{Comparison, ImageDiff, Outcome, Shown, Side, comparison, has_lines_too, stacked};
use crate::file_header::{bar, copy_path};
use crate::file_image::FileImage;
use crate::file_view::FilePreview;
use crate::shared_choice::{OnASwitch as _, choose};

impl Render for ImageDiff {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Once it's drawn, so a workspace that isn't shown doesn't compare its images.
        self.compare_if_wanted(cx);
        let drawn = self.drawn(cx);
        let body = match &drawn {
            Drawn::Loading => look::nothing_to_show("Loading…").into_any_element(),
            Drawn::Alone(_, image) => alone(image),
            Drawn::Flip(before, after) => stacked::flip(before, after, self.shown, cx.weak_entity()),
            Drawn::Difference(_, _) => stacked::difference(self.difference_shown(), cx),
            Drawn::SideBySide(before, after) => side_by_side(before, after),
            Drawn::Why(why) => look::nothing_to_show(why.clone()).into_any_element(),
        };
        let strip = self.told(&drawn).map(|told| strip(told, window, cx));
        let lines_too = self.review.read(cx).file().is_some_and(has_lines_too);
        let choices = choices(self.images().is_some(), lines_too, self.shown, &cx.weak_entity(), cx);
        v_flex().size_full().child(header(self.path.clone(), choices, window, cx)).children(strip).child(body)
    }
}

enum Drawn<'a> {
    Loading,
    Alone(&'static str, &'a FileImage),
    Flip(&'a FileImage, &'a FileImage),
    Difference(&'a FileImage, &'a FileImage),
    SideBySide(&'a Side, &'a Side),
    Why(SharedString),
}

pub(super) struct Told {
    /// `None` for a side that can't be drawn.
    pub(super) sides: Vec<(&'static str, Option<String>)>,
    /// Whether each side is over its own column, side by side, rather than all of them one after another.
    pub(super) over_columns: bool,
    pub(super) changed: Option<String>,
}

impl ImageDiff {
    fn drawn(&self, cx: &App) -> Drawn<'_> {
        match (&self.before, &self.after) {
            (Side::Loading, _) | (_, Side::Loading) => Drawn::Loading,
            (Side::Absent, Side::Image(image)) => Drawn::Alone("Added", image),
            (Side::Image(image), Side::Absent) => Drawn::Alone("Removed", image),
            (Side::Image(before), Side::Image(after)) => match comparison(cx) {
                Comparison::Flip => Drawn::Flip(before, after),
                Comparison::Difference => Drawn::Difference(before, after),
                Comparison::SideBySide => Drawn::SideBySide(&self.before, &self.after),
            },
            (Side::Image(_), _) | (_, Side::Image(_)) => Drawn::SideBySide(&self.before, &self.after),
            (_, Side::Other(why)) | (Side::Other(why), Side::Absent) => Drawn::Why(why.clone()),
            (Side::Absent, Side::Absent) => Drawn::Why("This file has no changes now".into()),
        }
    }

    /// `None` while there's no image to say anything of.
    fn told(&self, drawn: &Drawn<'_>) -> Option<Told> {
        let one = |name, image: &FileImage| Told {
            sides: vec![(name, Some(image.describe()))],
            over_columns: false,
            changed: None,
        };
        let about = |side: &Side| match side {
            Side::Image(image) => Some(image.describe()),
            Side::Loading | Side::Absent | Side::Other(_) => None,
        };
        Some(match drawn {
            Drawn::Loading | Drawn::Why(_) => return None,
            Drawn::Alone(name, image) => one(name, image),
            Drawn::Flip(before, after) => match self.shown {
                Shown::Before => one("Before", before),
                Shown::After => one("After", after),
            },
            Drawn::Difference(before, after) => {
                // Both in one line, which has room for what kind they are only when they aren't the same.
                let about = |image: &FileImage| if before.same_kind(after) { image.sizes() } else { image.describe() };
                let changed = match self.difference_shown() {
                    Outcome::Made(difference) => Some(difference.describe()),
                    Outcome::Comparing | Outcome::Failed => None,
                };
                Told {
                    sides: vec![("Before", Some(about(before))), ("After", Some(about(after)))],
                    over_columns: false,
                    changed,
                }
            }
            Drawn::SideBySide(before, after) => Told {
                sides: vec![("Before", about(before)), ("After", about(after))],
                over_columns: true,
                changed: None,
            },
        })
    }

    #[cfg(any(test, feature = "testing"))]
    pub(super) fn told_now(&self, cx: &App) -> Option<Told> {
        self.told(&self.drawn(cx))
    }
}

fn strip(told: Told, window: &Window, cx: &App) -> Div {
    let colors = look::colors(cx);
    let sides = told.sides.into_iter().map(|(name, about)| {
        let about =
            about.map(|about| div().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().child(about));
        h_flex()
            .min_w_0()
            .gap(look::Space::Small)
            .child(div().flex_none().text_color(colors.text).child(name))
            .children(about)
    });
    let strip = h_flex()
        .flex_none()
        .w_full()
        .h(look::BarSize::Small.height(window))
        .line_under(cx)
        .typeset(look::Type::Detail, window)
        .text_color(colors.text_muted);
    if told.over_columns {
        let columns = sides.map(|side| h_flex().flex_1().min_w_0().justify_center().child(side));
        return strip.px(look::Space::XLarge).gap(look::Space::XLarge).children(columns);
    }
    let changed = told.changed.map(|changed| {
        let swatch = div().flex_none().size(px(8.0)).corners(look::Corner::Glyph).bg(colors.modified);
        h_flex().flex_none().ml_auto().pl(look::Space::Large).gap(look::Space::Small).child(swatch).child(changed)
    });
    strip
        .pl(look::BarKind::Words.start())
        .pr(look::BarKind::END)
        .gap(look::Space::XLarge)
        .children(sides)
        .children(changed)
}

/// How much faster the folders in its path give up their room than its name, so the name is cut short only once the
/// folders are gone, and the choices stay whole.
const FOLDERS_SHRINK: f32 = 1000.0;
/// Room for `…/`, the least of the folders that's shown.
const FOLDERS_LEAST: Pixels = px(16.0);

fn header(path: Option<SharedString>, choices: Option<look::Switch>, window: &Window, cx: &App) -> impl IntoElement {
    let muted = look::colors(cx).text_muted;
    let path = path.unwrap_or_default();
    let (within, name) = path.rsplit_once('/').map_or(("", path.as_ref()), |(within, name)| (within, name));
    // Cut from the start, so the folder it's in shows longest, and never to less than `…/`, which a sliver of `…` would
    // read as a dot.
    // Against the name, which room left over once it's cut short would otherwise come between.
    let mut folders = div().overflow_hidden().whitespace_nowrap().text_ellipsis_start().text_right().text_color(muted);
    if !within.is_empty() {
        folders = folders.min_w(FOLDERS_LEAST).child(format!("{within}/"));
    }
    folders.style().flex_shrink = Some(FOLDERS_SHRINK);
    let copy = (!path.is_empty()).then(|| copy_path(&path, window, cx));
    let path = h_flex()
        .min_w_0()
        .child(folders)
        .child(div().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().child(name.to_string()));
    bar().child(path).children(copy).when_some(choices, look::Bar::end)
}

/// The ways to compare a pair of images, and the file tab's Source for a file with lines too. `None` when there's
/// neither.
fn choices(pair: bool, lines_too: bool, shown: Shown, view: &WeakEntity<ImageDiff>, cx: &App) -> Option<look::Switch> {
    let switch = look::switch(look::SwitchKind::Trackless);
    let switch = if pair { comparisons(switch, shown, view, cx) } else { switch };
    let source = FilePreview::Source;
    match (pair, lines_too) {
        (_, true) => Some(switch.words(source.id(), source.name(), false, move |_, cx| choose(source, cx))),
        (true, false) => Some(switch),
        (false, false) => None,
    }
}

fn comparisons(switch: look::Switch, shown: Shown, view: &WeakEntity<ImageDiff>, cx: &App) -> look::Switch {
    let chosen = comparison(cx);
    let flipped = |side: Shown| chosen == Comparison::Flip && shown == side;
    let flips = "Space flips between them";
    switch
        .words(
            "image-side-by-side",
            "Side by side",
            chosen == Comparison::SideBySide,
            shows(Comparison::SideBySide, view),
        )
        .words("image-before", "Before", flipped(Shown::Before), flips_to(Shown::Before, view))
        .tooltip(flips)
        .words("image-after", "After", flipped(Shown::After), flips_to(Shown::After, view))
        .tooltip(flips)
        .words("image-difference", "Difference", chosen == Comparison::Difference, shows(Comparison::Difference, view))
}

fn shows(comparison: Comparison, view: &WeakEntity<ImageDiff>) -> impl Fn(&mut Window, &mut App) + 'static {
    let view = view.clone();
    move |_, cx| {
        choose(comparison, cx);
        let _ = view.update(cx, |_, cx| cx.notify());
    }
}

fn flips_to(side: Shown, view: &WeakEntity<ImageDiff>) -> impl Fn(&mut Window, &mut App) + 'static {
    let view = view.clone();
    move |_, cx| {
        choose(Comparison::Flip, cx);
        let _ = view.update(cx, |t, cx| t.show_side(side, cx));
    }
}

fn alone(image: &FileImage) -> AnyElement {
    let (shown, size) = (image.clone(), image.size);
    let picture = fitted(size, Placed::Top, move |scale, cx| shown.whole(scale, cx));
    v_flex().flex_1().min_h_0().w_full().p(look::Space::XLarge).child(picture.flex_1().w_full()).into_any_element()
}

/// The same width, so both are drawn at one scale.
fn side_by_side(before: &Side, after: &Side) -> AnyElement {
    let covers = covers([before, after]);
    h_flex()
        .id("images-side-by-side")
        .flex_1()
        .min_h_0()
        .w_full()
        .p(look::Space::XLarge)
        .gap(look::Space::XLarge)
        .child(column(before, covers))
        .child(column(after, covers))
        .test_support()
        .into_any_element()
}

/// Draws a side's column, at the top left of what both cover, so a pixel is in the same place in each column.
fn column(side: &Side, covers: PixelSize) -> Div {
    let body = match side {
        Side::Image(image) => {
            let image = image.clone();
            let picture = fitted(covers, Placed::Top, move |scale, cx| image.within(covers, scale, cx));
            picture.flex_1().w_full().into_any_element()
        }
        Side::Other(why) => look::nothing_to_show(why.clone()).into_any_element(),
        Side::Loading | Side::Absent => look::nothing_to_show(SharedString::default()).into_any_element(),
    };
    v_flex().flex_1().min_w_0().h_full().child(body)
}

fn covers<const N: usize>(sides: [&Side; N]) -> PixelSize {
    sides.into_iter().fold(PixelSize::new(1, 1), |covers, side| match side {
        Side::Image(image) => PixelSize::new(covers.width.max(image.size.width), covers.height.max(image.size.height)),
        Side::Loading | Side::Absent | Side::Other(_) => covers,
    })
}
