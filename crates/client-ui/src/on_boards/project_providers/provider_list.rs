use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::{App, Div, ParentElement as _, Styled as _, Window, div};
use look::{IconSize, IconSizing as _, Lined as _, Space, Type, Typeset as _};

use super::{SettingsPage, SettingsWindow};

#[derive(Clone, Copy)]
enum Image {
    Ready(&'static str),
    RebuildFailed,
    Building,
    NoneYet,
    Local,
}

struct Provider {
    name: &'static str,
    kind: &'static str,
    size: &'static str,
    image: Image,
}

fn providers(sandbox: Image, local: &'static str) -> [Provider; 8] {
    [
        Provider { name: "Linux sandbox", kind: "Microsandbox", size: "16 CPUs · 10 GiB", image: sandbox },
        Provider { name: "Local", kind: "Local", size: local, image: Image::Local },
        Provider { name: "AWS", kind: "AWS", size: "8 CPUs · 16 GiB", image: Image::NoneYet },
        Provider {
            name: "Build account",
            kind: "AWS",
            size: "16 CPUs · 32 GiB",
            image: Image::Ready("Image ready · 1 hour ago"),
        },
        Provider { name: "Staging account", kind: "AWS", size: "4 CPUs · 8 GiB", image: Image::RebuildFailed },
        Provider { name: "Browser tests", kind: "Microsandbox", size: "8 CPUs · 16 GiB", image: Image::Building },
        Provider {
            name: "Small Linux",
            kind: "Microsandbox",
            size: "4 CPUs · 4 GiB",
            image: Image::Ready("Image ready · Yesterday"),
        },
        Provider { name: "Preview", kind: "Microsandbox", size: "16 CPUs · 32 GiB", image: Image::NoneYet },
    ]
}

impl Provider {
    fn icon(&self) -> Lucide {
        match self.kind {
            "Local" => Lucide::HardDrive,
            "AWS" => Lucide::Cloud,
            _ => Lucide::Cpu,
        }
    }

    fn status(&self) -> &'static str {
        match self.image {
            Image::Ready(when) => when,
            Image::RebuildFailed => "Rebuild failed",
            Image::Building => "Building image",
            Image::NoneYet => "No image yet",
            Image::Local => "Workspace scripts",
        }
    }

    fn mark(&self, window: &Window, cx: &App) -> Option<Icon> {
        let colors = look::colors(cx);
        let (icon, tint) = match self.image {
            Image::Ready(_) => (Lucide::CircleCheck, colors.done),
            Image::RebuildFailed => (Lucide::TriangleAlert, colors.warning),
            Image::Building => (Lucide::LoaderCircle, colors.text_muted),
            Image::NoneYet => (Lucide::Circle, colors.text_faint),
            Image::Local => return None,
        };
        Some(Icon::new(icon).sized(IconSize::Regular, window).text_color(tint))
    }

    fn row(&self, window: &Window, cx: &App) -> Div {
        let colors = look::colors(cx);
        let detail =
            if self.kind == self.name { self.size.to_owned() } else { format!("{}  ·  {}", self.kind, self.size) };
        let name = v_flex()
            .flex_1()
            .gap(Space::XSmall)
            .child(div().emphasis().text_color(colors.text).child(self.name))
            .child(div().typeset(Type::Detail, window).child(detail));
        h_flex()
            .py(Space::Medium)
            .gap(Space::Medium)
            .line_under(cx)
            .text_color(colors.text_muted)
            .child(Icon::new(self.icon()).sized(IconSize::Large, window))
            .child(name)
            .child(h_flex().gap(Space::Small).children(self.mark(window, cx)).child(self.status()))
            .child(Icon::new(Lucide::ChevronRight).sized(IconSize::Regular, window))
    }
}

pub(super) fn page(settings: &SettingsWindow, window: &Window, cx: &App) -> Div {
    let sandbox = if settings.page == SettingsPage::ProvidersBeforeSetup {
        Image::NoneYet
    } else {
        Image::Ready("Image ready · 2 hours ago")
    };
    let local = if settings.studio { "Runs directly on Mac Studio" } else { "Runs directly on this Mac" };
    let title = div().typeset(Type::PageTitle, window).child("Machine providers");
    let intro = div()
        .text_color(look::colors(cx).text_muted)
        .child("Choose a provider to set up images and workspace scripts for roundhouse.");
    v_flex()
        .gap(Space::XLarge)
        .child(v_flex().gap(Space::Small).child(title).child(intro))
        .child(v_flex().children(providers(sandbox, local).iter().map(|provider| provider.row(window, cx))))
}

pub(super) fn hub(window: &Window, cx: &App) -> Div {
    let colors = look::colors(cx);
    let intro =
        v_flex().gap(Space::Small).child(div().typeset(Type::PageTitle, window).child("Available providers")).child(
            div().text_color(colors.text_muted).child(
                "Projects on this Mac can use these providers. Choose a project to set up its images and scripts.",
            ),
        );
    let rows = v_flex().child(super::project::columns("Provider", "Where workspaces run", window, cx)).children(
        providers(Image::NoneYet, "Runs directly on this Mac").iter().map(|provider| {
            let place = if matches!(provider.image, Image::Local) {
                "Directly on this Mac"
            } else {
                "In a separate VM per workspace"
            };
            h_flex()
                .py(Space::Small)
                .gap(Space::Medium)
                .line_under(cx)
                .text_color(colors.text_muted)
                .child(Icon::new(provider.icon()).sized(IconSize::Large, window))
                .child(
                    v_flex()
                        .flex_1()
                        .gap(Space::XSmall)
                        .child(div().emphasis().text_color(colors.text).child(provider.name))
                        .children(
                            (provider.name != provider.kind)
                                .then(|| div().typeset(Type::Detail, window).child(provider.kind)),
                        ),
                )
                .child(place)
        }),
    );
    v_flex().gap(Space::XLarge).child(intro).child(rows)
}
