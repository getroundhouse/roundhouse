use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _, Pixels, RenderOnce, Role,
    SharedString, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, div, px, relative,
};

use crate::colors::colors;
use crate::controls::Button;
use crate::heights::BarSize;
use crate::icon_sizes::{IconSize, IconSizing as _};
use crate::lines::Lined as _;
use crate::menus::Menu;
use crate::region::Region;
use crate::shape::{Corner, EDGE, Shaped as _};
use crate::space::Space;
use crate::theme::PRESSED;
use crate::typography::{Type, Typeset as _};

/// A button there is a square as tall as its row, so its icon is further in than this, about where a phone's own apps
/// draw theirs.
pub(super) const END: Space = Space::XSmall;
/// As a share of its text's size, so the title and the line under it fit in the bar, which they wouldn't at their usual
/// heights.
pub(super) const LINE: f32 = 1.2;

type Build = Rc<dyn Fn(Menu, &mut Window, &mut App) -> Menu>;

pub fn top_bar(title: impl Into<SharedString>) -> TopBar {
    TopBar {
        title: title.into(),
        under: None,
        mark: None,
        start: Vec::new(),
        end: Vec::new(),
        clear: px(0.0),
        transparent: false,
        id: None,
        menu: None,
    }
}

#[derive(IntoElement)]
#[must_use]
pub struct TopBar {
    title: SharedString,
    under: Option<SharedString>,
    mark: Option<AnyElement>,
    start: Vec<Button>,
    end: Vec<Button>,
    clear: Pixels,
    transparent: bool,
    id: Option<ElementId>,
    menu: Option<(ElementId, Build)>,
}

impl TopBar {
    pub fn under(mut self, words: impl Into<SharedString>) -> Self {
        self.under = Some(words.into());
        self
    }

    pub fn mark(mut self, mark: impl IntoElement) -> Self {
        self.mark = Some(mark.into_any_element());
        self
    }

    pub fn start(mut self, button: Button) -> Self {
        self.start.push(button);
        self
    }

    pub fn end(mut self, button: Button) -> Self {
        self.end.push(button);
        self
    }

    /// Clear of what the device draws over the screen's top, such as its status bar, which the bar's surface runs up
    /// under.
    pub fn clear(mut self, top: Pixels) -> Self {
        self.clear = top;
        self
    }

    /// Let the surface behind the bar show through, including its rounded corners.
    pub fn transparent(mut self) -> Self {
        self.transparent = true;
        self
    }

    pub fn menu(
        mut self,
        id: impl Into<ElementId>,
        build: impl Fn(Menu, &mut Window, &mut App) -> Menu + 'static,
    ) -> Self {
        self.menu = Some((id.into(), Rc::new(build)));
        self
    }

    pub fn region(mut self, region: Region) -> Self {
        self.id = Some(region.id().into());
        self
    }

    pub fn id(mut self, id: impl Into<ElementId>) -> Self {
        self.id = Some(id.into());
        self
    }
}

impl RenderOnce for TopBar {
    /// As tall as a regular bar with the line under it, as every bar is, so its row is a line shorter, and each of its
    /// buttons is a square as tall as the row.
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let row = BarSize::Regular.height(window) - EDGE;
        let start = squared(self.start, row, window, cx);
        let end = squared(self.end, row, window, cx);
        let colors = colors(cx);
        let line = |kind: Type| div().typeset(kind, window).line_height(relative(LINE)).truncate();
        let names = v_flex()
            .min_w_0()
            .items_center()
            .child(line(Type::Body).emphasis().max_w_full().child(self.title.clone()))
            .when_some(self.under, |names, under| {
                names.child(line(Type::Detail).max_w_full().text_color(colors.text_muted).child(under))
            });
        let title = h_flex()
            .min_w_0()
            .flex_shrink(1.0)
            .gap(Space::Small)
            .px(Space::Small)
            .children(self.mark.map(|mark| div().flex_none().child(mark)))
            .child(names);
        // The sides share what the title leaves evenly, so the title is in the bar's middle whatever is at its ends,
        // and gives way only once it would run into the wider of them. A side is never narrower than its buttons,
        // which giving it a least width would let it be.
        let side = || h_flex().flex_1().flex_shrink_0().h_full();
        let title = match self.menu {
            Some((id, build)) => {
                let drawn = title
                    .child(
                        Icon::new(IconName::ChevronDown).sized(IconSize::Small, window).text_color(colors.text_muted),
                    )
                    .id(id)
                    .test_support()
                    .role(Role::Button)
                    .aria_label(self.title)
                    .py(Space::XSmall)
                    .corners(Corner::Control);
                let build = move |menu, window: &mut Window, cx: &mut App| build(menu, window, cx);
                let menu = crate::menus::Trigger::Title.menu(drawn, PRESSED.of(colors.text), build, window);
                // The kit holds the title in an element that keeps it whole, which would push the bar's buttons off its
                // end, so this one holds it to the room the sides leave.
                div().min_w_0().flex_shrink(1.0).child(menu).into_any_element()
            }
            None => title.into_any_element(),
        };
        let row = h_flex()
            .w_full()
            .h(row)
            .px(END)
            .child(side().children(start))
            .child(title)
            .child(side().justify_end().children(end));
        let drawn = div()
            .flex_none()
            .w_full()
            .pt(self.clear)
            .when(!self.transparent, |bar| bar.bg(colors.pane))
            .text_color(colors.text)
            .line_under(cx)
            .child(row);
        match self.id {
            Some(id) => drawn.id(id).test_support().into_any_element(),
            None => drawn.into_any_element(),
        }
    }
}

/// Each button a square `side` wide.
fn squared(buttons: Vec<Button>, side: Pixels, window: &Window, cx: &App) -> Vec<AnyElement> {
    buttons.into_iter().map(|button| button.drawn(window, cx).size(side).into_any_element()).collect()
}
