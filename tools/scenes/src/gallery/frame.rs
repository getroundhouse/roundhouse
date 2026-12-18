//! A picture shows only what its screen is about, so a change to one part of the window changes only the pictures of
//! that part.

use gpui_kit::test::{ElementSnapshot, TestWindowExt as _};
use gpui_kit::{App, SharedString, Window};
use image::RgbaImage;
use look::Region;

use super::steps::{Screen, Step};
use crate::support::{MENU, first_labelled_in};

/// In points, so the edges and corners of what it's about show against the pane.
const ROOM: f32 = 16.0;
/// How far past its bounds a menu's edge reaches, in points: the kit draws its ring and shadow outside them, the
/// shadow up to 6 points below it.
const MENU_EDGE: f32 = 8.0;
/// How far the chat's rows are inset from the pane's right edge, in points. The strip they leave holds the scrollbar
/// and the outline's ticks, which a [`Frame::Transcript`] takes in only by naming them.
const ROWS_INSET: f32 = 28.0;
/// In points. Room for the composer at its widest, 896 points and 16 of the pane each side, beside both sidebars at
/// their widest, 480 and 800, so a sidebar's width leaves the pictures of the chat alone.
pub(crate) const WIDE: f32 = 2208.0;

const NOTHING_MORE: &[Part] = &[];
pub(crate) const SIDEBAR: Frame = Frame::Exactly(Part::Region(Region::LeftSidebar), NOTHING_MORE);
pub(crate) const SIDEBAR_MENU: Frame = Frame::Exactly(Part::Region(Region::LeftSidebar), &[Part::Menu]);
pub(crate) const CHANGES: Frame = Frame::Exactly(Part::Region(Region::RightSidebar), NOTHING_MORE);
pub(crate) const TABS: Frame = Frame::Exactly(Part::Region(Region::TabBar), NOTHING_MORE);
pub(crate) const TABS_MENU: Frame = Frame::Exactly(Part::Region(Region::TabBar), &[Part::Menu]);
/// What's drawn in the tab that shows, such as a subagent's work, with the band between.
pub(crate) const TABS_AND_CHAT: Frame = Frame::Transcript(&[Part::Region(Region::TabBar)]);
pub(crate) const TERMINAL: Frame = Frame::Exactly(Part::Region(Region::TabBar), &[Part::Region(Region::Terminal)]);
pub(crate) const FILE: Frame = Frame::Exactly(Part::Region(Region::TabBar), &[Part::Region(Region::OpenFile)]);
pub(crate) const PROPOSAL: Frame = Frame::Exactly(Part::Region(Region::TabBar), &[Part::Region(Region::Proposal)]);
pub(crate) const COMPOSER: Frame = Frame::Around(Part::Region(Region::Composer), NOTHING_MORE);
pub(crate) const COMPOSER_MENU: Frame = Frame::Around(Part::Region(Region::Composer), &[Part::Menu]);
pub(crate) const DICTATION_CARD: Frame =
    Frame::Around(Part::Region(Region::Composer), &[Part::Region(Region::DictationCard)]);
pub(crate) const CONVERSATION_CARD: Frame =
    Frame::Around(Part::Region(Region::Composer), &[Part::Region(Region::ConversationCard)]);
pub(crate) const QUEUE: Frame = Frame::Around(Part::Region(Region::Queue), &[Part::Region(Region::Composer)]);
pub(crate) const QUEUE_OVER_A_QUESTION: Frame =
    Frame::Around(Part::Region(Region::Queue), &[Part::Region(Region::Question)]);
pub(crate) const CONTEXT: Frame = Frame::Around(Part::Region(Region::Composer), &[Part::Region(Region::ContextCard)]);
pub(crate) const TOOL_SERVERS: Frame =
    Frame::Around(Part::Region(Region::Composer), &[Part::Region(Region::ToolServersCard)]);
pub(crate) const QUESTION: Frame = Frame::Around(Part::Region(Region::Question), NOTHING_MORE);
pub(crate) const CONVERSATION_BAR: Frame = Frame::Around(Part::Region(Region::ConversationBar), NOTHING_MORE);
/// It reaches past the chat's column, and the line has an ID made from the screen's data, so the card is shown by
/// itself.
pub(crate) const TURN_CARD: Frame = Frame::Around(Part::Region(Region::TurnCard), NOTHING_MORE);
pub(crate) const WORKSPACE_CARD: Frame =
    Frame::Around(Part::Region(Region::Header), &[Part::Region(Region::WorkspaceCard)]);
pub(crate) const CHAT: Frame = Frame::Transcript(NOTHING_MORE);
pub(crate) const OUTLINE: Frame = Frame::Transcript(&[Part::Region(Region::Outline)]);

#[derive(Clone, Copy, Debug)]
pub(crate) enum Part {
    /// The app marks it with `look::InRegion::region`, which is what lets a test find it.
    Region(Region),
    /// The first visible line with this label, for a line whose ID depends on the chat.
    Line(&'static str),
    CodeBlock,
    /// The kit draws it over whatever's under it, so it's named alongside what it opened from.
    Menu,
}

/// One with something open, such as a menu or what a hover shows, has to show all of it.
pub(crate) enum Frame {
    /// Nothing checks that its screen is about the layout, so the owner judges it when approving the picture.
    Layout,
    /// A dialog dims all of the window. The gallery checks that every screen with one open has this frame.
    Dialog,
    /// Just the parts named, for parts of the window with their own edges, such as a sidebar.
    Exactly(Part, &'static [Part]),
    /// The parts named with room around them, for something drawn on the pane, such as the composer. The room is the
    /// pane's, so it reaches into a sidebar only beside something that does.
    Around(Part, &'static [Part]),
    /// The scrollbar and the outline are left out unless the outline is named, so the picture is only as wide as the
    /// rows are.
    Transcript(&'static [Part]),
}

impl Frame {
    /// Excludes parts as wide as the pane, where a wider window would only widen the picture.
    pub(crate) fn in_the_column(&self) -> bool {
        let in_it = |part: &Part| match part {
            Part::Region(region) => region_in_the_column(*region),
            Part::Line(_) | Part::CodeBlock | Part::Menu => true,
        };
        match self {
            Frame::Layout | Frame::Dialog | Frame::Exactly(..) => false,
            Frame::Around(first, more) => in_it(first) && more.iter().all(in_it),
            Frame::Transcript(more) => more.iter().all(in_it),
        }
    }
}

/// Every region is named, so a new one can't be left out.
fn region_in_the_column(region: Region) -> bool {
    match region {
        Region::Composer
        | Region::LatestButton
        | Region::Queue
        | Region::Goal
        | Region::Steps
        | Region::Question
        | Region::ConversationBar
        | Region::EditPreview
        | Region::TurnCard
        | Region::ContextCard
        | Region::ToolServersCard
        | Region::UsageCard
        | Region::DictationCard
        | Region::AgentPicker
        | Region::ConversationCard
        | Region::ReadAloudCard
        | Region::ReferenceCard => true,
        Region::LeftSidebar
        | Region::RightSidebar
        | Region::Header
        | Region::TabBar
        | Region::OpenFile
        | Region::FileBar
        | Region::Terminal
        | Region::Proposal
        | Region::SetupLog
        | Region::PushLine
        | Region::ReserveLine
        | Region::AccountWait
        | Region::Transcript
        | Region::Outline
        | Region::FindBar
        | Region::Home
        | Region::UpdateDetails
        | Region::WorkspaceCard
        | Region::WarningsCard
        | Region::AccountCard
        | Region::BuildLineCard
        | Region::CheckoutDetails => false,
    }
}

/// Crops the window's picture to the screen's frame, and says what's wrong with the frame. A frame that can't be
/// worked out shows the whole window, so the rest of what's wrong can still be found.
pub(crate) fn crop(screen: &Screen, window: &mut Window, image: &RgbaImage, cx: &mut App) -> (RgbaImage, Vec<String>) {
    let scale = window.scale_factor();
    let whole = Area { left: 0, top: 0, right: image.width(), bottom: image.height() };
    let mut problems = dialog_problem(&screen.frame, look::dialog_open(window, cx)).into_iter().collect::<Vec<_>>();
    let area = match area(&screen.frame, window, image, whole) {
        Ok(area) if area.is_empty() => {
            problems.push("its frame comes to nothing in the window, so it shows the whole window".to_string());
            whole
        }
        Ok(area) => area,
        Err(missing) => {
            problems.push(missing_problem(missing));
            whole
        }
    };
    for open in open(screen) {
        let shown = drawn(window, open, scale).map(|shown| shown.within(whole));
        if shown.is_some_and(|shown| !area.holds(shown)) {
            problems.push(format!("its frame cuts off {open:?}, which is open, so its frame has to name it too"));
        }
    }
    (crop_area(image, area), problems)
}

#[expect(clippy::expect_used, reason = "a broken fixture must stop the capture")]
fn crop_area(image: &RgbaImage, area: Area) -> RgbaImage {
    let width = area.right - area.left;
    let height = area.bottom - area.top;
    if area.left == 0 && area.top == 0 && width == image.width() && height == image.height() {
        return image.clone();
    }
    let src = image.as_raw();
    let src_stride = image.width() as usize * 4;
    let dst_stride = width as usize * 4;
    let left_bytes = area.left as usize * 4;
    let mut out = vec![0u8; dst_stride * height as usize];
    for row in 0..height as usize {
        let s = (area.top as usize + row) * src_stride + left_bytes;
        let d = row * dst_stride;
        out[d..d + dst_stride].copy_from_slice(&src[s..s + dst_stride]);
    }
    RgbaImage::from_raw(width, height, out).expect("buffer matches cropped dimensions")
}

/// `Err` is a part it names that the window didn't draw.
fn area(frame: &Frame, window: &Window, image: &RgbaImage, whole: Area) -> Result<Area, Part> {
    let scale = window.scale_factor();
    let room = to_pixels(ROOM, scale);
    let area = match frame {
        Frame::Layout | Frame::Dialog => whole,
        Frame::Exactly(first, more) => covering(window, *first, more, scale)?,
        Frame::Around(first, more) => {
            let covered = covering(window, *first, more, scale)?;
            covered.grown(room).within(covered.and(pane(window, scale, whole)))
        }
        Frame::Transcript(more) => {
            let transcript = covering(window, Part::Region(Region::Transcript), NOTHING_MORE, scale)?.within(whole);
            let rows = Area { right: transcript.right.saturating_sub(to_pixels(ROWS_INSET, scale)), ..transcript };
            let mut covered = drawn_in(image, rows);
            for &part in *more {
                covered = covered.and(drawn(window, part, scale).ok_or(part)?);
            }
            covered.grown(room).within(transcript.and(covered))
        }
    };
    Ok(area.within(whole))
}

/// A dialog dims the whole window, so a picture of only part of it would show part of what it dims.
fn dialog_problem(frame: &Frame, open: bool) -> Option<String> {
    match (frame, open) {
        (Frame::Dialog, false) => Some("its frame is Frame::Dialog, and no dialog is open".to_string()),
        (Frame::Layout | Frame::Exactly(..) | Frame::Around(..) | Frame::Transcript(_), true) => {
            Some("a dialog is open, which dims the whole window, so its frame has to be Frame::Dialog".to_string())
        }
        (Frame::Dialog, true)
        | (Frame::Layout | Frame::Exactly(..) | Frame::Around(..) | Frame::Transcript(_), false) => None,
    }
}

fn missing_problem(missing: Part) -> String {
    let why = match missing {
        Part::Region(region) => {
            format!("no element marked with `.region(Region::{region:?})` is drawn when its picture is taken")
        }
        Part::CodeBlock => "no code block with a language is drawn".to_string(),
        Part::Line(label) => format!("no line labelled {label:?} is drawn when its picture is taken"),
        Part::Menu => "no menu is open when its picture is taken".to_string(),
    };
    format!("its frame names {missing:?}, but {why}. `docs/spec/README.md` says what a screen's picture shows")
}

/// Each is checked only if it's drawn. A hover that waits for part of a card is checked only for that part, since
/// nothing the kit opens can be found by itself.
fn open(screen: &Screen) -> impl Iterator<Item = Open> + '_ {
    let shown = screen.steps.iter().filter_map(|step| {
        let Step::Hover { shows, .. } = step else { return None };
        Some(Open::Shown(shows))
    });
    std::iter::once(Open::Part(Part::Menu)).chain(shown)
}

#[derive(Clone, Copy, Debug)]
enum Open {
    Part(Part),
    Shown(&'static str),
}

fn drawn(window: &Window, open: impl Into<Open>, scale: f32) -> Option<Area> {
    let open = open.into();
    let found = match open {
        Open::Part(Part::Region(region)) => window.try_find(SharedString::from(region.id())),
        Open::Part(Part::Line(label)) => first_labelled_in(window, Region::Transcript, label),
        Open::Part(Part::Menu) => window.try_find(SharedString::from(MENU)),
        Open::Part(Part::CodeBlock) => {
            let label = window.try_find("code-block-language")?;
            window.try_find(label.path().iter().rev().nth(1)?.clone())
        }
        Open::Shown(id) => window.try_find(SharedString::from(id)),
    };
    let area = found.filter(ElementSnapshot::visible).map(|found| Area::of(&found, scale))?;
    Some(if matches!(open, Open::Part(Part::Menu)) { area.grown(to_pixels(MENU_EDGE, scale)) } else { area })
}

impl From<Part> for Open {
    fn from(part: Part) -> Self {
        Open::Part(part)
    }
}

/// An area in the picture's pixels, without its right and bottom edges.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Area {
    left: u32,
    top: u32,
    right: u32,
    bottom: u32,
}

impl Area {
    fn of(found: &ElementSnapshot, scale: f32) -> Self {
        let bounds = found.bounds();
        let to = |points: gpui_kit::Pixels| to_pixels(f32::from(points), scale);
        Area { left: to(bounds.left()), top: to(bounds.top()), right: to(bounds.right()), bottom: to(bounds.bottom()) }
    }

    fn is_empty(self) -> bool {
        self.right <= self.left || self.bottom <= self.top
    }

    fn and(self, other: Area) -> Area {
        Area {
            left: self.left.min(other.left),
            top: self.top.min(other.top),
            right: self.right.max(other.right),
            bottom: self.bottom.max(other.bottom),
        }
    }

    fn grown(self, by: u32) -> Area {
        Area {
            left: self.left.saturating_sub(by),
            top: self.top.saturating_sub(by),
            right: self.right + by,
            bottom: self.bottom + by,
        }
    }

    fn holds(self, other: Area) -> bool {
        self.left <= other.left && self.top <= other.top && other.right <= self.right && other.bottom <= self.bottom
    }

    fn within(self, other: Area) -> Area {
        let (left, top) = (self.left.max(other.left), self.top.max(other.top));
        Area { left, top, right: self.right.min(other.right).max(left), bottom: self.bottom.min(other.bottom).max(top) }
    }
}

/// `Err` is a part the window didn't draw.
fn covering(window: &Window, first: Part, more: &[Part], scale: f32) -> Result<Area, Part> {
    let mut covered = drawn(window, first, scale).ok_or(first)?;
    for &part in more {
        covered = covered.and(drawn(window, part, scale).ok_or(part)?);
    }
    Ok(covered)
}

/// All of the window where there are no sidebars.
fn pane(window: &Window, scale: f32, whole: Area) -> Area {
    let left = drawn(window, Part::Region(Region::LeftSidebar), scale).map_or(whole.left, |sidebar| sidebar.right);
    let right = drawn(window, Part::Region(Region::RightSidebar), scale).map_or(whole.right, |sidebar| sidebar.left);
    Area { left, right, ..whole }
}

/// The pane's colour is that of `area`'s top left corner. All of `area` if nothing is drawn there.
#[expect(clippy::unwrap_used, reason = "a broken fixture must stop the capture")]
fn drawn_in(image: &RgbaImage, area: Area) -> Area {
    if area.is_empty() {
        return area;
    }
    let pane = image.get_pixel(area.left, area.top).0;
    let (raw, stride, left) = (image.as_raw(), image.width() as usize * 4, area.left as usize);
    let width = area.right as usize - left;
    let mut pane_row = vec![0u8; width * 4];
    pane_row.as_chunks_mut::<4>().0.fill(pane);
    let (mut min_x, mut max_x, mut min_y, mut max_y) = (width, 0usize, area.bottom, 0u32);
    for y in area.top..area.bottom {
        let start = y as usize * stride + left * 4;
        let row = &raw[start..start + width * 4];
        if row == pane_row.as_slice() {
            continue;
        }
        (min_y, max_y) = (min_y.min(y), y + 1);
        if min_x > 0
            && row[..min_x * 4] != pane_row[..min_x * 4]
            && let Some(dx) = row[..min_x * 4].as_chunks::<4>().0.iter().position(|px| *px != pane)
        {
            min_x = dx;
        }
        if max_x < width
            && row[max_x * 4..] != pane_row[max_x * 4..]
            && let Some(rev) = row[max_x * 4..].as_chunks::<4>().0.iter().rposition(|px| *px != pane)
        {
            max_x += rev + 1;
        }
    }
    if min_y >= max_y {
        return area;
    }
    let (left, right) = (area.left + u32::try_from(min_x).unwrap(), area.left + u32::try_from(max_x).unwrap());
    Area { left, top: min_y, right, bottom: max_y }
}

#[test]
fn drawn_in_finds_the_tightest_box_of_non_pane_pixels() {
    let (pane, ink) = (image::Rgba([10, 20, 30, 255]), image::Rgba([250, 250, 250, 255]));
    let area = Area { left: 2, top: 3, right: 12, bottom: 9 };
    let mut img = RgbaImage::from_pixel(16, 12, pane);
    assert_eq!(drawn_in(&img, area), area);
    img.put_pixel(5, 4, ink);
    img.put_pixel(9, 7, ink);
    assert_eq!(drawn_in(&img, area), Area { left: 5, top: 4, right: 10, bottom: 8 });
    img.put_pixel(2, 6, ink);
    img.put_pixel(11, 8, ink);
    assert_eq!(drawn_in(&img, area), Area { top: 4, ..area });
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "clamped at zero first, and a place in a window is far smaller than u32's range"
)]
pub fn to_pixels(points: f32, scale: f32) -> u32 {
    (points * scale).round().max(0.0) as u32
}
