use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{AnyView, App, IntoElement as _, ParentElement as _, Styled as _, Window, px};
use look::on_boards::Undecided;
use look::{Lined as _, Menu, Space, TabWidth, Type, Typeset as _};
use protocol::model::ImageState;

use super::record::pane;
use crate::build_history::{Actions, Build, Layout};

#[derive(Clone, Copy)]
struct Sample {
    when: &'static str,
    reason: &'static str,
    revision: &'static str,
    image: ImageState,
    duration: &'static str,
    size: Option<&'static str>,
}

const BUILDS: [Sample; 6] = [
    Sample {
        when: "6 minutes ago",
        reason: "Manual rebuild",
        revision: "ea317c2",
        image: ImageState::Failed,
        duration: "1m 12s",
        size: None,
    },
    Sample {
        when: "2 hours ago",
        reason: "Image script changed",
        revision: "8dc42bd",
        image: ImageState::Current,
        duration: "5m 38s",
        size: Some("4.8 GiB"),
    },
    Sample {
        when: "Yesterday",
        reason: "Manual rebuild",
        revision: "8dc42bd",
        image: ImageState::Available,
        duration: "4m 27s",
        size: Some("4.3 GiB"),
    },
    Sample {
        when: "3 days ago",
        reason: "Image script changed",
        revision: "a3285da",
        image: ImageState::Available,
        duration: "6m 03s",
        size: Some("5.1 GiB"),
    },
    Sample {
        when: "6 days ago",
        reason: "Image script added",
        revision: "123d59f",
        image: ImageState::Removed,
        duration: "4m 12s",
        size: None,
    },
    Sample {
        when: "1 week ago",
        reason: "First build",
        revision: "7ea5421",
        image: ImageState::Removed,
        duration: "2m 49s",
        size: None,
    },
];

fn choices(state: ImageState) -> Actions {
    Actions { state, busy: false, offline: false, log_open: false }
}

pub fn build_rows(layout: Layout) -> Undecided {
    Undecided::new(move |window, cx| {
        let tabs = look::bar(look::BarKind::Tabs, look::BarSize::Regular)
            .child(look::tab("image", "Base image", TabWidth::Fits))
            .child(look::tab("history", "Build history", TabWidth::Fits).showing(true))
            .child(look::tab("scripts", "Workspace scripts", TabWidth::Fits));
        let mut table = v_flex().children(layout.headings(window, cx));
        for b in BUILDS {
            let build = Build {
                reason: b.reason.into(),
                started: b.when.into(),
                revisions: vec![format!("roundhouse {}", b.revision)],
                state: b.image,
                duration: Some(b.duration.into()),
                on_disk: b.size.map(str::to_owned),
            };
            let menu = choices(b.image).button(b.when, "Build actions".into(), |_, _, _| {});
            table = table.child(layout.row(build, menu, window, cx).line_under(cx));
        }
        let panel = pane(window, cx).gap(Space::Small);
        let panel = if layout == Layout::Narrow { panel.w(px(530.0)) } else { panel };
        panel.child(tabs).child(table).into_any_element()
    })
}

type Show = fn(&mut Window, &mut App, Populate) -> AnyView;
type Populate = Box<dyn Fn(Menu, &mut Window, &mut App) -> Menu>;

pub fn image_actions(state: ImageState, show: Show) -> Undecided {
    Undecided::new(move |window, cx| {
        let menu = show(window, cx, Box::new(move |menu, _, _| choices(state).menu(menu, |_, _, _| {})));
        h_flex()
            .bg(look::colors(cx).pane)
            .text_color(look::colors(cx).text)
            .typeset(Type::Body, window)
            .child(menu)
            .into_any_element()
    })
}
