use std::rc::Rc;

use gpui_kit::component::button::{Button as KitButton, ButtonCustomVariant, ButtonVariants as _};
use gpui_kit::component::menu::DropdownMenu;
use gpui_kit::component::{Disableable as _, Icon, Selectable};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Action, Anchor, App, ClickEvent, ElementId, FocusHandle, InteractiveElement, Interactivity, IntoElement,
    MouseButton, MouseDownEvent, ParentElement as _, Pixels, RenderOnce, SharedString, StyleRefinement, Styled, Window,
};

use super::ButtonKind;
use super::kinds::filled_states;
use super::shows::Shows;
use super::sizing::{Shape, Width};
use crate::ControlSize;
use crate::colors::colors;
use crate::dimensions::Input;
use crate::hand::Hand;
use crate::work::Work;

pub fn button(id: impl Into<ElementId>, kind: ButtonKind, size: ControlSize, words: impl Into<SharedString>) -> Button {
    let mut button = Button::new(kind.drawn(KitButton::new(id)), kind, Shape::Words(size));
    button.shows.words = Some(words.into());
    button
}

pub fn icon_button(id: impl Into<ElementId>, kind: ButtonKind, size: ControlSize, icon: impl Into<Icon>) -> Button {
    Button::new(kind.drawn(KitButton::new(id)), kind, Shape::Square(size)).icon(icon)
}

/// It's named by [`Button::accessibility_label`], since it has no words.
pub fn glyph_button(id: impl Into<ElementId>, kind: ButtonKind, size: ControlSize, glyph: impl IntoElement) -> Button {
    Button::new(kind.drawn(KitButton::new(id)).child(glyph), kind, Shape::Square(size))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Top,
    Right,
    Bottom,
    Left,
}

#[derive(IntoElement)]
#[must_use]
pub struct Button {
    /// Given its size as it's drawn, since that's when it's known which device it's drawn for.
    kit: KitButton,
    kind: ButtonKind,
    shape: Shape,
    shows: Shows,
    width: Option<Width>,
    stands_out: Vec<Side>,
    off: bool,
    waiting: bool,
    work: Option<Work>,
    tooltip: Option<Tooltip>,
    shown_while_over: Option<SharedString>,
}

/// Given to the kit as it's drawn, and only with a pointer, since under touch nothing rests on it.
enum Tooltip {
    Words(SharedString),
    WithAction { words: SharedString, action: Box<dyn Action>, context: Option<SharedString> },
}

impl Button {
    fn new(kit: KitButton, kind: ButtonKind, shape: Shape) -> Self {
        Button {
            kit,
            kind,
            shape,
            shows: Shows::default(),
            width: None,
            stands_out: Vec::new(),
            off: false,
            waiting: false,
            work: None,
            tooltip: None,
            shown_while_over: None,
        }
    }

    pub(crate) fn kit(mut self, change: impl FnOnce(KitButton) -> KitButton) -> Self {
        self.kit = change(self.kit);
        self
    }

    pub fn icon(mut self, icon: impl Into<Icon>) -> Self {
        self.shows.icon = true;
        self.kit(|kit| kit.icon(icon.into()))
    }

    pub fn after(self, element: impl IntoElement) -> Self {
        self.kit(|kit| kit.child(element))
    }

    /// Fades the words while the icon stays visible.
    pub fn words_opacity(mut self, opacity: f32) -> Self {
        if opacity < 1.0
            && let Some(words) = self.shows.words.take()
        {
            self.shows.label.get_or_insert_with(|| words.clone());
            self = self.after(gpui_kit::div().min_w_0().truncate().opacity(opacity).child(words));
        }
        self
    }

    pub fn track_focus(self, focus: &FocusHandle) -> Self {
        self.kit(|kit| kit.track_focus(focus))
    }

    /// Lets the words end in an ellipsis to keep the next control in place.
    pub fn gives_way(self) -> Self {
        self.kit(|kit| kit.min_w_0().flex_shrink(1.0))
    }

    pub fn on_hover(self, handler: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.kit(|kit| kit.on_hover(handler))
    }

    /// Under touch, it has none.
    pub fn tooltip(mut self, tooltip: impl Into<SharedString>) -> Self {
        self.tooltip = Some(Tooltip::Words(tooltip.into()));
        self
    }

    pub fn tooltip_with_action(
        mut self,
        tooltip: impl Into<SharedString>,
        action: &dyn Action,
        context: Option<&str>,
    ) -> Self {
        let context = context.map(|context| SharedString::from(context.to_string()));
        self.tooltip = Some(Tooltip::WithAction { words: tooltip.into(), action: action.boxed_clone(), context });
        self
    }

    /// Where its words don't say, as for a button that's only an icon.
    pub fn accessibility_label(mut self, label: impl Into<SharedString>) -> Self {
        self.shows.label = Some(label.into());
        self
    }

    /// Runs `handler` on a click, or on Enter or Space once it has the keyboard.
    pub fn on_click(self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.kit(|kit| kit.on_click(handler))
    }

    /// Runs `handler` as the pointer goes down, before it's let go, such as to open the menus as a menu bar does.
    pub fn on_press(self, handler: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static) -> Self {
        self.kit(|kit| kit.on_mouse_down(MouseButton::Left, handler))
    }

    /// Stops a press on the button reaching what it's in, for a button in something that takes presses too, such as a
    /// row.
    pub fn keeps_its_press(self) -> Self {
        self.on_press(|_, _, cx| cx.stop_propagation())
    }

    pub fn on(self, on: bool) -> Self {
        self.kit(|kit| kit.selected(on))
    }

    pub fn off(mut self, off: bool) -> Self {
        self.off = off;
        self
    }

    pub fn waiting(mut self, waiting: bool) -> Self {
        self.waiting = waiting;
        self
    }

    pub fn width(mut self, width: Pixels) -> Self {
        self.width = Some(Width::Of(width));
        self
    }

    pub fn of_work(mut self, work: Work) -> Self {
        self.work = Some(work);
        self
    }

    pub fn grows(self) -> Self {
        self.kit(Styled::flex_1)
    }

    pub fn full_width(mut self) -> Self {
        self.width = Some(Width::Full);
        self
    }

    /// Pulls it out by its room on `sides`, so its words or its icon line up with text or marks beside it or under it.
    /// Its fill, as the pointer lights it, then reaches past them by that room.
    pub fn stands_out(mut self, sides: &[Side]) -> Self {
        self.stands_out.extend_from_slice(sides);
        self
    }

    /// Shows only its icon in a compact layout, called by its words, so what it's beside, such as the line it acts on,
    /// keeps the room. One with no icon keeps its words.
    pub fn only_its_icon_when_compact(mut self) -> Self {
        self.shows.only_its_icon_when_compact = true;
        self
    }

    /// Shows it only while the pointer is over `group` or the keyboard's focus is on it, and it keeps its room. Under
    /// touch, where nothing rests on the group, it always shows.
    pub fn shown_while_over(mut self, group: impl Into<SharedString>) -> Self {
        self.shown_while_over = Some(group.into());
        self
    }

    /// A button with words shows that it opens a menu with a caret after them, and is on while the menu is open.
    pub fn menu(
        self,
        anchor: Anchor,
        build: impl Fn(crate::Menu, &mut Window, &mut App) -> crate::Menu + 'static,
    ) -> MenuButton {
        let caret = matches!(self.shape, Shape::Words(_));
        let trigger = Trigger(self.kit(|kit| kit.dropdown_caret(caret)));
        MenuButton { trigger, anchor, build: Rc::new(build), on_open_change: None }
    }

    pub(crate) fn drawn(self, window: &Window, cx: &App) -> KitButton {
        let pressable = !self.off && !self.waiting;
        let colors = colors(cx);
        let words = self.kind.words(colors);
        let (off, kind) = (self.off, self.kind);
        let fill = match (kind, self.work) {
            (ButtonKind::Removes, _) => Some(colors.error),
            (ButtonKind::Main, Some(work)) => work.hue(colors),
            _ => None,
        };
        let (kit, shape) = self.shows.given(self.kit, self.shape, window);
        let kit = match self.width {
            Some(Width::Of(width)) => shape.sized(kit, window).w(width),
            Some(Width::Full) => shape.sized(kit, window).w_full(),
            None => shape.sized(kit, window),
        };
        let out = -shape.room(window);
        let kit = self.stands_out.iter().fold(kit, |kit, side| match side {
            Side::Top => kit.mt(out),
            Side::Right => kit.mr(out),
            Side::Bottom => kit.mb(out),
            Side::Left => kit.ml(out),
        });
        let kit = match self.tooltip.filter(|_| Input::of(window) == Input::Pointer) {
            Some(Tooltip::Words(words)) => kit.tooltip(words),
            Some(Tooltip::WithAction { words, action, context }) => {
                kit.tooltip_with_action(words, action.as_ref(), context.as_deref())
            }
            None => kit,
        };
        let kit = match (fill, self.work) {
            // The kit draws a custom button's colour faintly, so the fill is set on the button itself, which hover and
            // press still change. Not while it's off, since the kit lays the button's own style over its greyed-out
            // one, which would keep the fill.
            (Some(fill), _) => {
                let (under_the_pointer, pressed) = filled_states(fill, colors);
                let style = ButtonCustomVariant::new(cx)
                    .color(fill)
                    .foreground(colors.on_main)
                    .hover(under_the_pointer)
                    .active(pressed);
                kit.custom(style).when(!off, |kit| kit.bg(fill))
            }
            (None, Some(work)) if kind == ButtonKind::Outlined => {
                kit.border_color(work.edge(colors)).text_color(work.text(colors))
            }
            _ => kit,
        };
        let kit = match self.shown_while_over.filter(|_| Input::of(window) == Input::Pointer) {
            // Clear rather than not drawn, since what isn't drawn isn't one of Tab's stops.
            Some(group) => kit
                .opacity(0.0)
                .group_hover(group, |style| style.opacity(1.0))
                .focus_visible(|style| style.opacity(1.0)),
            None => kit,
        };
        kit.disabled(self.off)
            .loading(self.waiting)
            .when(pressable, Hand::hand)
            // Not while it's off, as with the fill.
            .when_some(words.filter(|_| !self.off), Styled::text_color)
    }
}

impl RenderOnce for Button {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.drawn(window, cx)
    }
}

/// Selecting a button turns it on, so a button can open what the kit opens from something, such as a popover, which
/// marks it on while it's open.
impl Selectable for Button {
    fn selected(self, selected: bool) -> Self {
        self.on(selected)
    }

    fn is_selected(&self) -> bool {
        self.kit.is_selected()
    }

    fn open(self, open: bool) -> Self {
        self.kit(|kit| kit.open(open))
    }

    fn is_open(&self) -> bool {
        self.kit.is_open()
    }
}

type Build = Rc<dyn Fn(crate::Menu, &mut Window, &mut App) -> crate::Menu>;

type OpenChange = Rc<dyn Fn(&bool, &mut Window, &mut App)>;

#[derive(IntoElement)]
#[must_use]
pub struct MenuButton {
    trigger: Trigger,
    anchor: Anchor,
    build: Build,
    on_open_change: Option<OpenChange>,
}

impl MenuButton {
    /// Told whether it's open now.
    pub fn on_open_change(mut self, change: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_open_change = Some(Rc::new(change));
        self
    }

    pub(crate) fn stands_out(mut self, sides: &[Side]) -> Self {
        self.trigger = Trigger(self.trigger.0.stands_out(sides));
        self
    }
}

impl RenderOnce for MenuButton {
    fn render(self, window: &mut Window, _: &mut App) -> impl IntoElement {
        let build = self.build;
        let menu = self.trigger.dropdown_menu_with_anchor(
            self.anchor,
            crate::menu(move |menu, window, cx| build(menu, window, cx), window),
        );
        menu.when_some(self.on_open_change, |menu, change| {
            menu.on_open_change(move |open, window, cx| change(open, window, cx))
        })
    }
}

/// The kit's menu needs to be able to style it, to mark it on while the menu is open. It's no one's but
/// [`MenuButton`]'s, so nothing else styles a button.
#[derive(IntoElement)]
struct Trigger(Button);

impl RenderOnce for Trigger {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.0.drawn(window, cx)
    }
}

impl Selectable for Trigger {
    fn selected(self, selected: bool) -> Self {
        Trigger(self.0.selected(selected))
    }

    fn is_selected(&self) -> bool {
        self.0.is_selected()
    }

    fn open(self, open: bool) -> Self {
        Trigger(self.0.open(open))
    }

    fn is_open(&self) -> bool {
        self.0.is_open()
    }
}

impl DropdownMenu for Trigger {}

impl Styled for Trigger {
    fn style(&mut self) -> &mut StyleRefinement {
        self.0.kit.style()
    }
}

impl InteractiveElement for Trigger {
    fn interactivity(&mut self) -> &mut Interactivity {
        self.0.kit.interactivity()
    }
}
