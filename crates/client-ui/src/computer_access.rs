//! Settings' Computer access page, where the person at a computer chooses which hubs can ask to run commands there.

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::{App, Div, ParentElement as _, SharedString, Styled as _, Window, div, px};
use look::{IconSize, IconSizing as _, Lined as _, Space, Toggle, Type, Typeset as _};

pub const TITLE: &str = "Computer access";
pub const ICON: Lucide = Lucide::Network;

/// `on` is off for every hub at first.
pub fn allowed_hub(id: impl Into<SharedString>, name: impl Into<SharedString>, on: bool) -> AllowedHub {
    let name = name.into();
    let toggle = look::toggle(id.into(), on).accessibility_label(format!("Allow command requests from {name}"));
    AllowedHub { name, icon: Lucide::Server, toggle }
}

pub struct AllowedHub {
    name: SharedString,
    icon: Lucide,
    toggle: Toggle,
}

impl AllowedHub {
    /// The hub on this computer.
    #[must_use]
    pub fn here(mut self) -> Self {
        self.icon = Lucide::Laptop;
        self
    }

    #[must_use]
    pub fn on_flip(mut self, flip: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.toggle = self.toggle.on_flip(flip);
        self
    }

    fn row(self, window: &Window, cx: &App) -> Div {
        let icon = Icon::new(self.icon).sized(IconSize::Large, window).text_color(look::colors(cx).text_muted);
        h_flex()
            .gap(Space::Medium)
            .py(Space::Large)
            .line_under(cx)
            .child(icon)
            .child(div().flex_1().min_w_0().emphasis().child(self.name))
            .child(self.toggle)
    }
}

pub struct ComputerAccess {
    /// What this computer is called.
    pub computer: SharedString,
    pub local: AllowedHub,
    pub saved: Vec<AllowedHub>,
}

impl ComputerAccess {
    pub fn draw(self, window: &Window, cx: &App) -> Div {
        let choose = format!("Choose which hubs can ask to run commands on {}.", self.computer);
        let title = v_flex()
            .gap(Space::Small)
            .child(div().typeset(Type::PageTitle, window).child(TITLE))
            .child(div().text_color(look::colors(cx).text_muted).child(choose));
        let none_saved = self.saved.is_empty();
        let hubs = v_flex()
            .child(div().typeset(Type::Heading, window).child("Allow requests from"))
            .child(self.local.row(window, cx))
            .children(self.saved.into_iter().map(|hub| hub.row(window, cx)));
        let none = none_saved.then(|| {
            v_flex().gap(Space::Small).child(div().typeset(Type::Heading, window).child("No saved hubs")).child(help(
                "Choose “Connect another hub…” from the hub switcher at the top left. New hubs start with requests off.",
                window,
                cx,
            ))
        });
        let approval = v_flex().gap(Space::Small).child(div().emphasis().child("Who can approve requests")).child(help(
            "Anyone connected to an allowed hub can approve commands in its chats. Commands run as you. The agent receives the output, which stays in the chat.",
            window,
            cx,
        ));
        v_flex().w_full().gap(Space::XXLarge).child(title).child(hubs).children(none).child(approval)
    }
}

fn help(words: &'static str, window: &Window, cx: &App) -> Div {
    div().max_w(px(600.0)).typeset(Type::Detail, window).text_color(look::colors(cx).text_muted).child(words)
}
