use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::{AnyElement, App, Div, IntoElement, ParentElement, RenderOnce, Styled as _, Window, div, px};
use look::{IconSize, IconSizing as _, Lined as _, RowSize, Space, Type, Typeset as _};

use super::rows::{Row, Standing};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PermissionsOn {
    /// The app's page, with only what the app uses.
    App,
    ThisMac,
    Studio,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PermissionsShown {
    Off,
    Allowed,
}

/// Scenes give the sidebar above and below the Permissions row, then App settings' own list for the app's page.
#[derive(IntoElement)]
pub struct PermissionsWindow {
    scenes: Vec<AnyElement>,
    on: PermissionsOn,
    shown: PermissionsShown,
}

pub fn permissions_window(on: PermissionsOn, shown: PermissionsShown) -> PermissionsWindow {
    PermissionsWindow { scenes: Vec::new(), on, shown }
}

impl PermissionsWindow {
    /// Another Mac's rows have no button, since this app can't open System Settings there.
    fn rows(&self) -> Vec<Row> {
        let studio = self.on == PermissionsOn::Studio;
        let standing = match self.shown {
            PermissionsShown::Allowed => Standing::Allowed,
            PermissionsShown::Off => Standing::Off,
        };
        let fix = (!studio).then_some("Open System Settings");
        let (disk, screen, control, local) = if studio {
            (
                "On Mac Studio, go to System Settings → Privacy & Security → Full Disk Access. Click +, press ⌘⇧G and enter /usr/local/lib/roundhouse/Roundhouse Hub.app, then choose Bypass System Protections.",
                "On Mac Studio, go to System Settings → Privacy & Security → Screen & System Audio Recording and turn on Roundhouse Hub. Then start a new chat.",
                "On Mac Studio, go to System Settings → Privacy & Security → System & App Protection Override. Click +, choose Roundhouse Hub under Recently Requested, then Override System Protections. Then start a new chat.",
                "On Mac Studio, go to System Settings → Privacy & Security → Local Network and look for Roundhouse Hub.",
            )
        } else {
            (
                "Go to System Settings → Privacy & Security → Full Disk Access. Click +, choose Roundhouse, then Bypass System Protections.",
                "Go to System Settings → Privacy & Security → Screen & System Audio Recording and turn on Roundhouse. Then start a new chat.",
                "Go to System Settings → Privacy & Security → System & App Protection Override. Click +, choose Roundhouse Hub under Recently Requested, then Override System Protections. Then start a new chat.",
                "Go to System Settings → Privacy & Security → Local Network and look for Roundhouse Hub.",
            )
        };
        vec![
            Row {
                name: "Full Disk Access",
                does: "Lets agents open any folder without macOS asking about each one, such as Desktop, Documents and Downloads.",
                standing,
                listed: Some(disk),
                fix,
            },
            Row {
                name: "Screen Recording",
                does: "Lets agents take screenshots, such as to check what they’ve built.",
                standing,
                listed: Some(screen),
                fix,
            },
            Row {
                name: "Control other apps",
                does: "Lets agents click and type in apps while Computer use is on.",
                standing,
                listed: Some(control),
                fix,
            },
            Row {
                name: "Local Network",
                does: "Lets agents reach other devices on your network. macOS doesn’t say whether it’s allowed.",
                standing: Standing::Unsaid,
                listed: Some(local),
                fix,
            },
        ]
    }

    fn page(&self, window: &Window, cx: &App) -> Div {
        let colors = look::colors(cx);
        let about = match self.on {
            PermissionsOn::App => "What macOS lets the Roundhouse app do. Agents’ permissions are under Hub settings.",
            PermissionsOn::ThisMac => "What macOS lets agents do on this Mac.",
            PermissionsOn::Studio => {
                "What macOS lets agents do on Mac Studio. Change these on that Mac, in person or through screen sharing."
            }
        };
        let header = v_flex()
            .gap(Space::Small)
            .child(div().typeset(Type::PageTitle, window).child("Permissions"))
            .child(div().text_color(colors.text_muted).max_w(px(720.0)).child(about));
        let rows = match self.on {
            PermissionsOn::App => app_rows(),
            PermissionsOn::ThisMac => std::iter::once(background()).chain(self.rows()).collect(),
            PermissionsOn::Studio => self.rows(),
        };
        let list = v_flex().children(rows.into_iter().map(|row| row.draw(window, cx)));
        v_flex().w_full().max_w(px(880.0)).gap(Space::Medium).child(header).child(list)
    }
}

fn background() -> Row {
    Row {
        name: "Run in the background",
        does: "Lets agents on this Mac keep working when you quit or update. You can always stop the hub and quit from the menu bar.",
        standing: Standing::Allowed,
        listed: None,
        fix: None,
    }
}

fn app_rows() -> Vec<Row> {
    let row = |name, does| Row { name, does, standing: Standing::Allowed, listed: None, fix: None };
    vec![
        row(
            "Notifications",
            "Tells you when an agent needs you, and counts the workspaces that do on the Dock’s icon.",
        ),
        row("Microphone", "Hears what you dictate, on this Mac."),
        row(
            "Input Monitoring",
            "Keeps dictating while you hold Space, even if something else comes in front for a moment, and hears the right Command key held to dictate in other apps.",
        ),
        Row {
            name: "Control other apps",
            does: "Puts what you dictate in other apps into the field you’re typing in.",
            standing: Standing::Off,
            listed: Some(
                "Go to System Settings → Privacy & Security → System & App Protection Override. Click +, choose Roundhouse under Recently Requested, then Override System Protections.",
            ),
            fix: Some("Open System Settings"),
        },
    ]
}

impl ParentElement for PermissionsWindow {
    fn extend(&mut self, children: impl IntoIterator<Item = AnyElement>) {
        self.scenes.extend(children);
    }
}

impl RenderOnce for PermissionsWindow {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = look::colors(cx);
        let mut scenes = std::mem::take(&mut self.scenes).into_iter();
        let sidebar = v_flex()
            .flex_none()
            .w(px(290.0))
            .h_full()
            .overflow_hidden()
            .bg(colors.sidebar)
            .children(scenes.next().map(|top| div().flex_none().h(px(427.0)).overflow_hidden().child(top)))
            .child(permissions_row(self.on != PermissionsOn::App, window, cx))
            .children(scenes.next());
        let app_settings =
            scenes.next().map(|list| div().flex_none().w(px(220.0)).h_full().overflow_hidden().child(list));
        let page = self.page(window, cx);
        h_flex()
            .items_start()
            .w(px(1320.0))
            .h(px(860.0))
            .overflow_hidden()
            .bg(colors.pane)
            .text_color(colors.text)
            .typeset(Type::Body, window)
            .child(sidebar)
            .children(app_settings)
            .child(div().flex_1().min_w_0().h_full().px(Space::XXLarge).pt(px(56.0)).child(page))
    }
}

fn permissions_row(chosen: bool, window: &Window, cx: &App) -> Div {
    let row = look::list_row("permissions", RowSize::Regular)
        .listed("Permissions")
        .chosen(chosen)
        .child(Icon::new(Lucide::ShieldCheck).sized(IconSize::Large, window))
        .child(div().flex_1().child("Permissions"));
    v_flex().flex_none().h(px(40.0)).justify_center().px(Space::Small).line_right(cx).child(row)
}
