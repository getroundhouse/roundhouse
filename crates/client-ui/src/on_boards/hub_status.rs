//! The same hub menu is available when the sidebar is closed.

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{IconName, h_flex};
use gpui_kit::{AnyView, App, IntoElement as _, ParentElement as _, Styled as _, Window, div, px};
use look::on_boards::Undecided;
use look::{ButtonKind, ControlSize, Menu, Space, Type, Typeset as _};

use super::push_access::push_title;

#[derive(Clone, Copy)]
pub enum HubStatus {
    Reconnecting,
    Offline,
    Stopped,
}

impl HubStatus {
    fn label(self) -> &'static str {
        match self {
            Self::Reconnecting => "Studio · Reconnecting",
            Self::Offline => "Studio · Offline",
            Self::Stopped => "This Mac · Stopped",
        }
    }

    fn choices(self, menu: Menu, pairing: Lucide) -> Menu {
        let menu = menu.width(px(272.0));
        let here = look::menu_row("This Mac").icon(Lucide::Laptop);
        let studio = look::menu_row("Studio").icon(Lucide::Server);
        let menu = match self {
            Self::Stopped => menu
                .row(crate::sidebar::start_hub())
                .separator()
                .row(here.chosen(true).note("Stopped", look::NoteKind::Detail))
                .row(studio),
            Self::Offline => menu
                .label("Retrying automatically")
                .row(crate::sidebar::retry_hub())
                .separator()
                .row(here)
                .row(studio.chosen(true).note("Offline", look::NoteKind::Detail)),
            Self::Reconnecting => menu.row(here).row(studio.chosen(true).note("Reconnecting", look::NoteKind::Detail)),
        };
        menu.row(look::menu_row("Build server").icon(Lucide::Server))
            .separator()
            .row(look::menu_row("Pair a device with this Mac…").icon(pairing).off(matches!(self, Self::Stopped)))
            .row(look::menu_row("Connect another hub…").icon(Lucide::Plus))
    }
}

pub fn hub_corner(status: HubStatus, unavailable: Lucide) -> Undecided {
    Undecided::new(move |window, cx| {
        let toggle =
            look::icon_button("toggle-sidebar", ButtonKind::Borderless, ControlSize::Small, IconName::PanelLeft)
                .accessibility_label("Show sidebar");
        let icon = (!matches!(status, HubStatus::Reconnecting)).then_some(unavailable);
        let hub = crate::sidebar::compact_hub(status.label().into(), icon, window, cx);
        let corner = h_flex().flex_none().gap(Space::XSmall).child(toggle).child(hub);
        let title = match status {
            HubStatus::Offline => push_title("aspen").into_any_element(),
            HubStatus::Reconnecting | HubStatus::Stopped => {
                div().typeset(Type::Body, window).emphasis().child("aspen").into_any_element()
            }
        };
        let start =
            h_flex().flex_1().min_w_0().gap(Space::Large).child(corner).child(div().flex_1().min_w_0().child(title));
        let files =
            look::icon_button("toggle-diff", ButtonKind::Borderless, ControlSize::Regular, IconName::PanelRight)
                .accessibility_label("Show diff");
        look::bar(look::BarKind::Words, look::BarSize::Regular).child(start).child(files).into_any_element()
    })
}

type Populate = Box<dyn Fn(Menu, &mut Window, &mut App) -> Menu>;
type ShowMenu = fn(&mut Window, &mut App, Populate) -> AnyView;

pub fn hub_menu(status: HubStatus, pairing: Lucide, show: ShowMenu) -> Undecided {
    Undecided::new(move |window, cx| {
        let menu = show(window, cx, Box::new(move |menu, _, _| status.choices(menu, pairing)));
        h_flex().text_color(look::colors(cx).text).typeset(Type::Body, window).child(menu).into_any_element()
    })
}
