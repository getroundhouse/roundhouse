use clearance::{Clearance, MenusButton, WindowButtons};
use gpui_kit::{App, Global, Pixels, Window, px};
use look::motion::Sliding;

use super::clearance;

/// Close enough that the usual width is easy to get back to.
const SNAP: Pixels = px(8.0);
/// The least room left between the sidebars, so a chat can still be read there.
const BETWEEN: Pixels = px(360.0);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Side {
    /// The workspaces.
    Left,
    /// The changes.
    Right,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Sidebar {
    Open,
    Hidden,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Chosen {
    pub(crate) sidebar: Sidebar,
    /// As dragged, its inner edge included. It's this wide only while the window has the room.
    pub(super) width: Pixels,
    /// From 0 to 1.
    pub(super) open: Sliding,
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Beside {
    /// The workspace has changes to list, including while Settings covers it.
    pub(crate) changes: bool,
    /// Show hub status in the corner if the switcher is hidden.
    pub(crate) compact_hub: bool,
}

#[derive(Clone, Copy, Default)]
pub(super) struct Placed {
    pub(super) beside: Beside,
    /// Left then right, whether or not all of each shows.
    pub(super) widths: (Pixels, Pixels),
    /// From the window's edge.
    pub(super) shown: (Pixels, Pixels),
    pub(super) clearance: Clearance,
    /// Whether either sidebar is sliding, so what's beside them is laid out again on the next frame.
    pub(super) sliding: bool,
    pub(super) folded: Folded,
}

/// A sidebar opened over a narrow workspace leaves both saved choices alone.
#[derive(Clone, Copy, Default)]
pub(super) struct Folded {
    left: bool,
    right: bool,
    over: Option<Side>,
}

impl Folded {
    fn contains(self, side: Side) -> bool {
        match side {
            Side::Left => self.left,
            Side::Right => self.right,
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Sides {
    pub(super) left: Chosen,
    pub(super) right: Chosen,
    pub(super) placed: Placed,
}

impl Global for Sides {}

impl Default for Sides {
    /// Both start open, so the workspaces and a workspace's changes are in view from the start.
    fn default() -> Self {
        let open = |side: Side| Chosen { sidebar: Sidebar::Open, width: side.usual_width(), open: Sliding::at(1.0) };
        Self { left: open(Side::Left), right: open(Side::Right), placed: Placed::default() }
    }
}

impl Sides {
    pub(super) fn of(cx: &App) -> Self {
        cx.try_global::<Sides>().copied().unwrap_or_default()
    }

    fn folded(self, across: Pixels, left_showing: bool) -> Folded {
        let room = across - BETWEEN;
        let left = room < Side::Left.limits().narrowest;
        let remaining = if left_showing && !left { room - Side::Left.limits().narrowest } else { room };
        let right = remaining < Side::Right.limits().narrowest;
        let mut folded = Folded { left, right, over: None };
        folded.over = self.placed.folded.over.filter(|side| folded.contains(*side));
        folded
    }

    /// Fits both sidebars into `across`. To leave [`BETWEEN`], the right one gives way first, since it has more to
    /// give, then the left, each no further than its narrowest. A sliding sidebar's width goes by how far the other is
    /// open, not by how far it's open itself, so it slides as one piece and nothing in it is laid out again.
    pub(super) fn fitted(self, across: Pixels, open: (f32, f32)) -> (Pixels, Pixels) {
        let room = across - BETWEEN;
        let (left_limits, right_limits) = (Side::Left.limits(), Side::Right.limits());
        let right_beside_the_left = (room - self.left.width).clamp(right_limits.narrowest, self.right.width);
        let left = (room - right_beside_the_left * open.1).clamp(left_limits.narrowest, self.left.width);
        let right = (room - left * open.0).clamp(right_limits.narrowest, self.right.width);
        (left, right)
    }

    /// Goes by what's chosen, not by how the two are fitted now, so dragging an edge back gets back the width it had.
    pub(super) fn kept_beside(self, side: Side) -> Pixels {
        let open = |chosen: Chosen| chosen.sidebar == Sidebar::Open;
        match side {
            Side::Left if open(self.right) && self.placed.beside.changes && !self.placed.folded.right => {
                Side::Right.limits().narrowest
            }
            Side::Right if open(self.left) => self.left.width,
            Side::Left | Side::Right => px(0.0),
        }
    }
}

pub(crate) fn place(beside: Beside, buttons: WindowButtons, menus: MenusButton, window: &mut Window, cx: &mut App) {
    let mut sides = Sides::of(cx);
    let across = window.viewport_size().width;
    let left = sides.left.open.draw(window, cx);
    let folded = sides.folded(across, sides.left.sidebar == Sidebar::Open || left > 0.0);
    let right = if beside.changes && !folded.right { sides.right.open.draw(window, cx) } else { 0.0 };
    let open = (if folded.left { 0.0 } else { left }, right);
    // Read after `draw`, which asks for the next frame while a slide is on its way, so a frame that finds one still
    // sliding has asked for the next, which finds it at rest.
    let sliding = sides.left.open.moving(cx) || (beside.changes && !folded.right && sides.right.open.moving(cx));
    let mut widths = sides.fitted(across, open);
    // In whole pixels, so what's beside it stays on them as it moves.
    let shown = ((widths.0 * open.0).round(), (widths.1 * open.1).round());
    let compact_hub = beside.compact_hub && shown.0 == px(0.0) && folded.over != Some(Side::Left);
    let clearance = Clearance::new(buttons, menus, shown, compact_hub);
    // Leave a strip of the workspace exposed for dismissing a temporary sidebar.
    let widest = across - px(120.0);
    match folded.over {
        Some(Side::Left) => widths.0 = sides.left.width.min(widest),
        Some(Side::Right) => widths.1 = sides.right.width.min(widest),
        None => {}
    }
    sides.placed = Placed { beside, widths, shown, clearance, sliding, folded };
    cx.set_global(sides);
}

/// Width of the workspace itself, unchanged by a sidebar over it.
pub(crate) fn between(window: &Window, cx: &App) -> Pixels {
    let (left, right) = Sides::of(cx).placed.shown;
    window.viewport_size().width - left - right
}

pub(crate) fn sliding(cx: &App) -> bool {
    Sides::of(cx).placed.sliding
}

pub(super) struct Limits {
    /// The narrowest the sidebar goes, which still fits a workspace's name, or a file's.
    pub(super) narrowest: Pixels,
    pub(super) widest: Pixels,
}

impl Side {
    /// Its inner edge included. As wide as the sidebars `docs/reference/inspiration.md` measures, so the layout feels
    /// familiar.
    pub(super) const fn usual_width(self) -> Pixels {
        match self {
            Side::Left => px(290.0),
            Side::Right => px(432.0),
        }
    }

    pub(super) const fn limits(self) -> Limits {
        match self {
            Side::Left => Limits { narrowest: px(220.0), widest: px(480.0) },
            Side::Right => Limits { narrowest: px(300.0), widest: px(800.0) },
        }
    }

    pub(crate) fn chosen(self, cx: &App) -> Chosen {
        let sides = Sides::of(cx);
        match self {
            Side::Left => sides.left,
            Side::Right => sides.right,
        }
    }

    pub(super) fn choose(self, chosen: Chosen, cx: &mut App) {
        let mut sides = Sides::of(cx);
        match self {
            Side::Left => sides.left = chosen,
            Side::Right => sides.right = chosen,
        }
        cx.set_global(sides);
    }

    pub(crate) fn over(self, cx: &App) -> bool {
        Sides::of(cx).placed.folded.over == Some(self)
    }

    /// The target of a slide, including a temporary sidebar opened in a narrow window.
    pub(crate) fn state(self, cx: &App) -> Sidebar {
        let folded = Sides::of(cx).placed.folded;
        if !folded.contains(self) {
            self.chosen(cx).sidebar
        } else if folded.over == Some(self) {
            Sidebar::Open
        } else {
            Sidebar::Hidden
        }
    }

    /// Coming from a page with no sidebar leaves the person's choice and width alone.
    pub(crate) fn slide_in(self, cx: &mut App) {
        let mut chosen = self.chosen(cx);
        if chosen.sidebar == Sidebar::Open {
            chosen.open = Sliding::at(0.0);
            chosen.open.go(1.0, cx);
            self.choose(chosen, cx);
        }
    }

    /// The view that draws it has to be told to draw again.
    pub(crate) fn toggle(self, cx: &mut App) {
        let mut sides = Sides::of(cx);
        let folded = &mut sides.placed.folded;
        if folded.contains(self) {
            folded.over = (folded.over != Some(self)).then_some(self);
            cx.set_global(sides);
            return;
        }
        dismiss(cx);
        let mut chosen = self.chosen(cx);
        let (sidebar, open) = match chosen.sidebar {
            Sidebar::Open => (Sidebar::Hidden, 0.0),
            Sidebar::Hidden => (Sidebar::Open, 1.0),
        };
        chosen.sidebar = sidebar;
        chosen.open.go(open, cx);
        self.choose(chosen, cx);
    }

    pub(crate) fn width(self, cx: &App) -> Pixels {
        let (left, right) = Sides::of(cx).placed.widths;
        match self {
            Side::Left => left,
            Side::Right => right,
        }
    }

    /// `None` once none of it shows.
    pub(crate) fn shown(self, cx: &App) -> Option<Pixels> {
        if self.over(cx) {
            return Some(self.width(cx));
        }
        let (left, right) = Sides::of(cx).placed.shown;
        let shown = match self {
            Side::Left => left,
            Side::Right => right,
        };
        (shown > px(0.0)).then_some(shown)
    }

    /// `across` is the window's width.
    pub(super) fn drag_to(self, width: Pixels, across: Pixels, cx: &mut App) -> Change {
        let width = dragged(self, width, across - Sides::of(cx).kept_beside(self));
        let chosen = self.chosen(cx);
        let change = Change::of(self, chosen.width, width);
        if change != Change::Unchanged {
            self.choose(Chosen { width, ..chosen }, cx);
        }
        change
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Change {
    Unchanged,
    Dragged,
    /// It came to the usual width. Only arriving there counts, so the trackpad doesn't tap again as the pointer moves
    /// on.
    ToUsual,
}

impl Change {
    pub(super) fn of(side: Side, from: Pixels, to: Pixels) -> Self {
        if to == from {
            Change::Unchanged
        } else if to == side.usual_width() {
            Change::ToUsual
        } else {
            Change::Dragged
        }
    }
}

/// `room` is what the other sidebar leaves of the window.
pub(super) fn dragged(side: Side, width: Pixels, room: Pixels) -> Pixels {
    let Limits { narrowest, widest } = side.limits();
    let widest = widest.min(room - BETWEEN).max(narrowest);
    let usual = side.usual_width();
    if (width - usual).abs() <= SNAP && usual <= widest {
        return usual;
    }
    width.round().clamp(narrowest, widest)
}

pub(crate) fn dismiss(cx: &mut App) {
    let mut sides = Sides::of(cx);
    if sides.placed.folded.over.take().is_some() {
        cx.set_global(sides);
    }
}
