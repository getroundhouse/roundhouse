use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;
use std::time::Instant;

use element::ListElement;
use gpui_kit::base::motion::transition;
use gpui_kit::base::{ScrollBounce, ScrollbarHandle};
use gpui_kit::component::IconName;
use gpui_kit::component::button::{Button, ButtonCustomVariant, ButtonVariants as _};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Bounds, Context, ElementId, EntityId, InteractiveElement as _, IntoElement, ParentElement as _,
    Pixels, Point, Role, Size, StatefulInteractiveElement as _, Styled as _, Window, div, point, px, size,
};
use look::motion::Scrolling;
use look::{InRegion as _, Off as _, Region, Sizing as _};
use protocol::model::Seq;
use state::{Place, State};

use super::{Reading, element, state};
use crate::around_column;
use crate::scroll_area::hears_the_wheel;
use crate::selection::{Scrolled, Scroller, Selection};
use crate::texts::Of;
use crate::transcript::Transcript;

/// The space above the first row and below the last.
pub(crate) const EDGE: look::Space = look::Space::Small;

/// How far the button back to the latest row rests above what's under the chat, such as the composer.
const LATEST_BUTTON_ROOM: look::Space = look::Space::Small;
/// How far the button back to the latest row rises to where it rests as it fades in.
const LATEST_BUTTON_RISE: Pixels = px(4.0);

pub(crate) struct Rows<D, W, O> {
    /// `None` for a row that hasn't been fetched.
    pub(crate) draw: D,
    /// Is told the whole range in and near the window to keep, and the lowest unfetched row to fetch around, if any.
    pub(crate) want: W,
    pub(crate) row_of: O,
}

#[derive(Clone)]
pub struct TranscriptList {
    pub(super) state: Rc<RefCell<State>>,
    /// Drawn again when the list moves.
    pub(super) view: EntityId,
    pub(super) selection: Selection,
}

impl TranscriptList {
    pub(crate) fn new(selection: Selection, cx: &mut Context<Transcript>) -> Self {
        Self { state: Rc::new(RefCell::new(State::new())), view: cx.entity_id(), selection }
    }

    pub fn row_count(&self) -> usize {
        self.state.borrow().heights.rows()
    }

    /// Where the list's top is, as the last frame laid the rows out. After the wheel has turned or the list has been
    /// sent to a row, it's where the list was until the next frame.
    pub fn top(&self) -> Place {
        self.state.borrow().top()
    }

    /// Rows only come and go at the end.
    pub(crate) fn set_rows(&self, rows: usize, loaded: Vec<Range<usize>>) {
        self.state.borrow_mut().set_rows(rows, loaded);
    }

    /// When it's next drawn, or with the few measured in each frame if it's out of sight.
    pub(crate) fn out_of_date(&self, rows: Range<usize>) {
        self.state.borrow_mut().out_of_date(rows);
    }

    pub(crate) fn all_out_of_date(&self) {
        self.state.borrow_mut().all_out_of_date();
    }

    /// Keeps `row` where it is in the window, so what they clicked stays under the pointer, as far as the session's end
    /// lets it.
    pub(crate) fn keep_still(&self, row: usize, open: bool) {
        self.state.borrow_mut().keep_still(row, open);
    }

    pub(crate) fn hold_at(&self, row: usize) {
        self.state.borrow_mut().hold_at(row);
    }

    pub(crate) fn is_holding(&self) -> bool {
        self.state.borrow().is_holding()
    }

    pub(crate) fn let_go(&self) {
        self.state.borrow_mut().let_go();
    }

    pub fn go_to_row(&self, row: usize) {
        self.state.borrow_mut().go_to_row(row);
    }

    /// Leaves the same space above the row as at the start of the chat.
    pub(crate) fn go_to_row_with_margin(&self, row: usize) {
        self.state.borrow_mut().go_to_row_with_margin(row, EDGE.size());
    }

    /// Shows `row` at the list's bottom until something else moves the list. A row taller than the list shows from its
    /// start, and one near the start of the session shows where it is with the first row at the top.
    pub(crate) fn go_to_row_at_bottom(&self, row: usize) {
        self.state.borrow_mut().go_to_row_at_bottom(row);
    }

    pub(crate) fn keep_prompt_at_bottom(&self, seq: Seq, row: usize) {
        self.state.borrow_mut().at_bottom(row, Some(seq));
    }

    pub(crate) fn follow_prompt(&self, locate: impl FnOnce(Seq) -> Option<usize>) {
        self.state.borrow_mut().follow_prompt(locate);
    }

    /// The row [`TranscriptList::go_to_row_at_bottom`] sent to its bottom, until something else moves it, or else its
    /// end, or once someone has scrolled away from that, the last row with more than a pixel in the list.
    pub(crate) fn reading(&self) -> Reading {
        self.state.borrow().reading()
    }

    pub(crate) fn below_view(&self, row: usize) -> bool {
        row >= self.state.borrow().shown.end
    }

    pub(crate) fn shows(&self, row: usize) -> bool {
        self.state.borrow().shown.contains(&row)
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn viewport(&self) -> Bounds<Pixels> {
        self.state.borrow().viewport
    }

    pub(crate) fn scroll_down(&self, by: Pixels) {
        self.state.borrow_mut().scroll_by(-by);
    }

    /// By the heights the list has for its rows, as it was last laid out.
    pub fn scrolled(&self) -> Pixels {
        self.state.borrow().scrolled()
    }

    pub fn go_to_latest(&self) {
        self.state.borrow_mut().go_to_latest();
    }

    /// Under Reduce Motion it's there in the next frame.
    pub(super) fn scroll_to_latest(&self, scrolling: Scrolling) {
        self.state.borrow_mut().head_to_latest(scrolling);
    }

    /// The first loaded row, which is as far up as the list goes without loading more.
    pub(super) fn first_loaded(&self) -> usize {
        self.state.borrow().first_loaded()
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn thumb(&self) -> (f32, Pixels) {
        let state = self.state.borrow();
        let furthest = state.furthest();
        let fraction = if furthest > px(0.0) { state.scrolled() / furthest } else { 1.0 };
        (fraction, furthest + state.tall())
    }

    /// The session's log can be a page ahead of that, since pages arrive on another thread.
    #[cfg(any(test, feature = "testing"))]
    pub fn loaded_rows(&self) -> usize {
        self.state.borrow().loaded_rows()
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn rows_drawn(&self) -> u64 {
        self.state.borrow().rows_drawn
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn rows_to_measure(&self) -> usize {
        self.state.borrow().out_of_date_near_the_top(usize::MAX).len()
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn heights_measured(&self, row: usize) -> Vec<Pixels> {
        self.state.borrow().measures.get(&row).cloned().unwrap_or_default()
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn row_height(&self, row: usize) -> Option<Pixels> {
        self.state.borrow().heights.measured(row)
    }

    pub(crate) fn is_scrolled_up(&self) -> bool {
        self.state.borrow().is_scrolled_up()
    }

    /// `in_view` is less than where it shows the rows where something lies over it, such as Find's bar. `room_under` is
    /// what's left between the list and what's under it, such as the composer, which the button back to the latest row
    /// counts as part of the room it needs.
    pub(crate) fn render(
        &self,
        id: ElementId,
        rows: Rows<
            impl FnMut(usize, &mut Window, &mut App) -> Option<AnyElement> + 'static,
            impl Fn(Range<usize>, Option<usize>) + 'static,
            impl Fn(Of) -> Option<usize> + 'static,
        >,
        in_view: impl Fn(Bounds<Pixels>) -> Bounds<Pixels> + 'static,
        room_under: Pixels,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let Rows { draw: mut row, want, row_of } = rows;
        let (rows, view) = (self.row_count(), self.view);
        // The space at each end is part of the first and last rows, so it scrolls with them.
        let spaced = move |ix: usize, window: &mut Window, cx: &mut App| {
            let content = row(ix, window, cx)?;
            let spaced = div()
                .w_full()
                .when(ix == 0, |d| d.pt(EDGE))
                .when(ix + 1 == rows, |d| d.pb(EDGE))
                .child(div().w_full().min_w_0().px(look::Space::Medium).child(content));
            Some(spaced.into_any_element())
        };
        let element = ListElement {
            id: ElementId::from((id.clone(), "rows")),
            state: self.state.clone(),
            row: Box::new(spaced),
            want: Rc::new(want),
        };
        let scrolling = ScrollingTexts { list: self.clone(), row_of: Box::new(row_of), in_view: Box::new(in_view) };
        let selecting = Scrolled::new((id.clone(), "selecting"), scrolling, &self.selection, element);
        let bounce = ScrollBounce::new((id.clone(), "bounce"), self, selecting).on_scroll(move |_, cx| cx.notify(view));
        let viewport = div()
            .id((id.clone(), "viewport"))
            // Read out as a log, where what's added is news.
            .role(Role::Log)
            .size_full()
            .min_h_0()
            .min_w_0()
            .child(bounce)
            .vertical_scrollbar(self);
        div()
            .region(Region::Transcript)
            .relative()
            .size_full()
            .min_h_0()
            .overflow_hidden()
            // Before the rows, so a block in one knows which gesture the wheel is part of when it hears it.
            .child(hears_the_wheel())
            .child(viewport)
            .children(self.jump_button(id, room_under, window, cx))
            .into_any_element()
    }

    /// It sits on the composer's left edge, which reaches a little past the column's, so it's over the edge of the chat
    /// and out of the way of a prompt at the column's right.
    pub(super) fn jump_button(
        &self,
        id: ElementId,
        room_under: Pixels,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<gpui_kit::Div> {
        let wanted = self.is_scrolled_up() && !self.state.borrow().is_heading_to_latest();
        let shown = transition(
            (id.clone(), "jump-button-visibility"),
            if wanted { 1.0 } else { 0.0 },
            look::motion::fade(),
            window,
            cx,
        );
        if shown <= 0.0 {
            return None;
        }
        let colors = look::colors(cx);
        let edge = colors.control_edge;
        // Its edge is lighter than a line, so it reads as something to press over whatever is under it rather than as
        // a divider. A custom button's edge is its colour whatever state it's in, so the edge stays as the pointer
        // lights it, where a secondary button's edge would turn to a line's colour.
        let style = ButtonCustomVariant::new(cx).color(edge).hover(colors.raised_hover).active(colors.raised_pressed);
        let list = self.clone();
        // A regular button's square, as a button over the chat is, so it's easy to hit there. The kit draws a custom
        // button's colour faintly as its fill, so the pane's colour is set on the button itself, which hover and press
        // still change. Its edge and icon are set there too, over the kit's style for a button that's off, so it looks
        // the same as it fades out, off so it isn't pressed again.
        let button = Button::new((id, "jump-to-latest"))
            .custom(style)
            .sized_square(look::ControlSize::Regular, window)
            .icon(IconName::ChevronDown)
            .accessibility_label("Jump to latest")
            .tooltip("Jump to latest")
            .border(look::EDGE)
            .border_color(edge)
            .bg(colors.pane)
            .text_color(colors.text)
            .on_click(move |_, _, cx| {
                list.scroll_to_latest(Scrolling::set_off(cx));
                cx.notify(list.view);
            })
            .off_while(!wanted);
        // In a box only as big as the button, which takes the pointer from what's under it, such as a tool call's line,
        // which a narrow pane has under it, so a click doesn't open the call too, but lets the wheel through to the
        // chat. The box is also the button's region, which a picture of it is cut to.
        let button = div().block_mouse_except_scroll().region(Region::LatestButton).child(button);
        // Rising to where it rests, with what the list leaves under it counted in.
        let bottom = LATEST_BUTTON_ROOM.size() - room_under - LATEST_BUTTON_RISE * (1.0 - shown);
        Some(
            div()
                .absolute()
                .left_0()
                .right_0()
                .bottom(bottom)
                .opacity(shown)
                .child(around_column(div().flex().child(button))),
        )
    }
}

impl ScrollbarHandle for TranscriptList {
    fn viewport_bounds(&self) -> Bounds<Pixels> {
        self.state.borrow().viewport
    }

    fn offset(&self) -> Point<Pixels> {
        point(px(0.0), -self.state.borrow().bar_scrolled())
    }

    fn set_offset(&self, offset: Point<Pixels>) {
        self.state.borrow_mut().bar_scroll_to(-offset.y);
    }

    fn content_size(&self) -> Size<Pixels> {
        let state = self.state.borrow();
        size(state.viewport.size.width, state.bar_tall())
    }

    fn start_drag(&self) {
        self.state.borrow_mut().start_drag();
    }

    fn end_drag(&self) {
        self.state.borrow_mut().end_drag();
    }
}

struct ScrollingTexts {
    list: TranscriptList,
    row_of: Box<dyn Fn(Of) -> Option<usize>>,
    in_view: Box<dyn Fn(Bounds<Pixels>) -> Bounds<Pixels>>,
}

impl Scroller for ScrollingTexts {
    fn in_view(&self, bounds: Bounds<Pixels>) -> Bounds<Pixels> {
        (self.in_view)(bounds)
    }

    fn scroll_down(&self, by: Pixels) {
        self.list.scroll_down(by);
    }

    fn scrolled(&self) -> Pixels {
        self.list.scrolled()
    }

    /// Where more of the chat loads above it, if there's more.
    fn to_start(&self) {
        self.list.go_to_row(self.list.first_loaded());
    }

    fn to_end(&self, now: Instant) {
        self.list.scroll_to_latest(Scrolling::since(now));
    }

    /// Goes to the row of `of` if it didn't show, putting it at the top if it's above those that showed, and at the
    /// bottom if it's below. Says whether it went.
    fn show(&self, of: Of) -> bool {
        let Some(row) = (self.row_of)(of).filter(|row| !self.list.shows(*row)) else { return false };
        if row < self.list.top().row {
            self.list.go_to_row(row);
        } else {
            self.list.go_to_row_at_bottom(row);
        }
        true
    }
}
