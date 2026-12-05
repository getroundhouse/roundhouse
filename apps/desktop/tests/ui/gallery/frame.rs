//! A picture shows only what its screen is about, so a change to one part of the window changes only the pictures of
//! that part.

#![cfg(test)]

use gpui_kit::test::{ElementSnapshot, TestWindowExt as _};
use gpui_kit::{App, SharedString, Window};
use image::RgbaImage;
use look::Region;

use super::steps::{Screen, Step};
use crate::support::{MENU, first_labelled_in};

/// In points, so the edges and corners of what it's about show against the pane.
const ROOM: f32 = 16.;
/// How far past its bounds a menu's edge reaches, in points: the kit draws its ring and shadow outside them, the
/// shadow up to 6 points below it.
const MENU_EDGE: f32 = 8.;
/// How far the chat's rows are inset from the pane's right edge, in points. The strip they leave holds the scrollbar
/// and the outline's ticks, which a [`Frame::Transcript`] takes in only by naming them.
const ROWS_INSET: f32 = 28.;
/// In points. Room for the composer at its widest, 896 points and 16 of the pane each side, beside both sidebars at
/// their widest, 480 and 800, so a sidebar's width leaves the pictures of the chat alone.
pub(crate) const WIDE: f32 = 2208.;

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
    /// A line found by its label, for a line whose ID is made from data the screen can't know. One several lines have
    /// is the first of them that shows in the chat.
    Line(&'static str),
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
    /// A frame that names anything as wide as the pane, such as the tab bar, isn't, since a wider window would only
    /// make its picture wider.
    pub(crate) fn in_the_column(&self) -> bool {
        let in_it = |part: &Part| match part {
            Part::Region(region) => region_in_the_column(*region),
            Part::Line(_) | Part::Menu => true,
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
        | Region::Steps
        | Region::Question
        | Region::ConversationBar
        | Region::EditPreview
        | Region::TurnCard
        | Region::ContextCard
        | Region::ToolServersCard
        | Region::UsageCard
        | Region::DictationCard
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
        | Region::CheckoutDetails
        | Region::WindowButtons => false,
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
    let image = image::imageops::crop_imm(image, area.left, area.top, area.right - area.left, area.bottom - area.top);
    (image.to_image(), problems)
}

/// A frame that can't be worked out shows the whole window.
pub(crate) fn shows_the_chats_scrollbar(frame: &Frame, window: &Window, image: &RgbaImage) -> bool {
    let scale = window.scale_factor();
    let whole = Area { left: 0, top: 0, right: image.width(), bottom: image.height() };
    let Some(transcript) = drawn(window, Part::Region(Region::Transcript), scale) else { return false };
    let strip = Area { left: transcript.right.saturating_sub(to_pixels(ROWS_INSET, scale)), ..transcript };
    let shown = area(frame, window, image, whole).unwrap_or(whole);
    !shown.within(strip.within(whole)).is_empty()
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
#[derive(Clone, Copy)]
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
fn drawn_in(image: &RgbaImage, area: Area) -> Area {
    if area.is_empty() {
        return area;
    }
    let pane = *image.get_pixel(area.left, area.top);
    let mut drawn: Option<Area> = None;
    for y in area.top..area.bottom {
        for x in area.left..area.right {
            if *image.get_pixel(x, y) != pane {
                let here = Area { left: x, top: y, right: x + 1, bottom: y + 1 };
                drawn = Some(drawn.map_or(here, |drawn| drawn.and(here)));
            }
        }
    }
    drawn.unwrap_or(area)
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "clamped at zero first, and a place in a window is far smaller than u32's range"
)]
pub(crate) fn to_pixels(points: f32, scale: f32) -> u32 {
    (points * scale).round().max(0.) as u32
}
