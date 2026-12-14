use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::{App, Div, ParentElement as _, Styled as _, Window, div};
use look::{ButtonKind, ControlSize, IconSize, IconSizing as _, Lined as _, Space, Type, Typeset as _};

use super::{image_script, provider};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Build {
    Preparing,
    PreparationFailed,
    AddingScript,
    Ready,
    WithoutScript,
    FirstFailed,
    RebuildFailed,
    Editing,
    Rebuilding,
    Rebuilt,
}

impl Build {
    pub(super) fn ready(self) -> bool {
        matches!(self, Self::Ready | Self::Rebuilt | Self::WithoutScript)
    }

    pub(super) fn with_compiler(self) -> bool {
        matches!(self, Self::Editing | Self::Rebuilding | Self::Rebuilt)
    }
}

pub(super) fn image(build: Build, window: &Window, cx: &App) -> Div {
    let status = match build {
        Build::Preparing => return preparing(window, cx),
        Build::PreparationFailed => return preparation_failed(window, cx),
        Build::AddingScript | Build::Rebuilding => building(build, window, cx),
        Build::Ready | Build::Rebuilt | Build::WithoutScript => ready(build, window, cx),
        Build::FirstFailed => failed(
            build,
            "First build failed",
            "New workspaces on Linux sandbox can’t start until an image is ready.",
            window,
            cx,
        ),
        Build::RebuildFailed | Build::Editing => {
            failed(build, "Rebuild failed", "New workspaces still use the image built 2 hours ago.", window, cx)
        }
    };
    let image = v_flex().gap(Space::XLarge).child(status).children((!build.ready()).then(look::line));
    if build == Build::WithoutScript {
        image.child(provider::offer(window, cx))
    } else {
        image.child(image_script::script(build, window, cx))
    }
}

fn heading(mark: Lucide, title: &'static str, tone: look::Color, window: &Window, cx: &App) -> Div {
    let mark = Icon::new(mark).sized(IconSize::Large, window).text_color(tone.of(look::colors(cx)));
    h_flex().gap(Space::Small).child(mark).child(div().typeset(Type::Heading, window).child(title))
}

fn output(window: &Window, cx: &App) -> Div {
    provider::lines(window, cx).text_color(look::colors(cx).text_muted).line_left(cx).pl(Space::Large)
}

fn log_view(output: Div, window: &Window, cx: &App) -> Div {
    let colors = look::colors(cx);
    let header = h_flex()
        .gap(Space::Small)
        .child(Icon::new(Lucide::Terminal).sized(IconSize::Regular, window).text_color(colors.text_muted))
        .child(div().emphasis().child("Build log"))
        .child(div().flex_1())
        .child(look::button("full-log", ButtonKind::Quiet, ControlSize::Small, "View full log"));
    v_flex().gap(Space::Small).child(header).child(output)
}

fn preparing(window: &Window, cx: &App) -> Div {
    let title = heading(Lucide::LoaderCircle, "Preparing the first image", look::Color::text_muted(), window, cx);
    let log = output(window, cx).child("Started Linux sandbox").child("Prepared roundhouse").child("Cloning signals…");
    v_flex()
        .gap(Space::Small)
        .child(title)
        .child(
            div()
                .text_color(look::colors(cx).text_muted)
                .child("The agent will start in a workspace on Linux sandbox once both repositories are ready."),
        )
        .child(div().mt(Space::Medium).child(log_view(log, window, cx)))
}

fn preparation_failed(window: &Window, cx: &App) -> Div {
    let title = heading(Lucide::TriangleAlert, "Couldn’t prepare Linux sandbox", look::Color::warning(), window, cx);
    let colors = look::colors(cx);
    let actions = h_flex()
        .gap(Space::Small)
        .child(look::button("repositories", ButtonKind::Main, ControlSize::Regular, "Open repositories"))
        .child(look::button("retry", ButtonKind::Outlined, ControlSize::Regular, "Retry"))
        .child(look::button("log", ButtonKind::Quiet, ControlSize::Regular, "View full log"));
    v_flex()
        .gap(Space::Large)
        .child(
            v_flex().gap(Space::XSmall).child(title).child(
                div()
                    .text_color(colors.text_muted)
                    .child("The setup agent can’t start on Linux sandbox until the first image is ready."),
            ),
        )
        .child(
            output(window, cx)
                .child(div().text_color(colors.error).child("Couldn’t clone northwind/signals."))
                .child("Check the repository address and access on Mac Studio."),
        )
        .child(actions)
}

fn building(build: Build, window: &Window, cx: &App) -> Div {
    let impact = if build == Build::Rebuilding {
        "New workspaces still use the image built 2 hours ago."
    } else {
        "New workspaces still use the first image with both repositories and the agent tools."
    };
    let colors = look::colors(cx);
    let title = heading(Lucide::LoaderCircle, "Rebuilding the image", look::Color::text_muted(), window, cx);
    let elapsed = div().ml_auto().text_color(colors.text_muted).child("1 min 24 sec");
    let log = output(window, cx)
        .child(if build.with_compiler() { "Setting up protobuf-compiler…" } else { "Installing build tools…" })
        .child(div().text_color(colors.done).child("Installed build tools"))
        .child(format!("$ {}", image_script::BUILD))
        .child(div().text_color(colors.text_muted).child("   Compiling daemon v0.1.0"));
    v_flex()
        .gap(Space::Small)
        .child(title.child(elapsed))
        .child(div().text_color(colors.text_muted).child(impact))
        .child(div().mt(Space::Medium).child(log_view(log, window, cx)))
}

fn ready(build: Build, window: &Window, cx: &App) -> Div {
    let (impact, signals) = if build == Build::Rebuilt {
        ("New workspaces use the image built just now. Existing workspaces keep their machines.", "c72b880")
    } else if build == Build::WithoutScript {
        ("New workspaces have both repositories and the agent tools.", "5f21b47")
    } else {
        ("New workspaces use the image built 2 hours ago.", "5f21b47")
    };
    let title = heading(Lucide::CircleCheck, "Base image ready", look::Color::done(), window, cx);
    let actions = h_flex()
        .ml_auto()
        .gap(Space::Small)
        .child(look::button("log", ButtonKind::Quiet, ControlSize::Regular, "View log"))
        .child(look::button("rebuild", ButtonKind::Outlined, ControlSize::Regular, "Rebuild").icon(Lucide::RefreshCw));
    let row = |name: &'static str, commit: &'static str| {
        let colors = look::colors(cx);
        h_flex()
            .gap(Space::Small)
            .py(Space::Medium)
            .line_under(cx)
            .child(Icon::new(Lucide::Folder).sized(IconSize::Regular, window).text_color(colors.text_muted))
            .child(div().flex_1().child(name))
            .child(Icon::new(Lucide::GitBranch).sized(IconSize::Regular, window).text_color(colors.text_muted))
            .child(div().text_color(colors.text_muted).child("main"))
            .child(div().ml(Space::XLarge).typeset_code(window, cx).child(commit))
    };
    v_flex()
        .gap(Space::XSmall)
        .child(title.child(actions))
        .child(div().text_color(look::colors(cx).text_muted).child(impact))
        .child(
            v_flex().mt(Space::Medium).line_over(cx).child(row("roundhouse", "9ab251c")).child(row("signals", signals)),
        )
}

fn failed(build: Build, label: &'static str, impact: &'static str, window: &Window, cx: &App) -> Div {
    let title = heading(Lucide::TriangleAlert, label, look::Color::warning(), window, cx);
    let editing = build == Build::Editing;
    let tools = h_flex()
        .gap(Space::Small)
        .child(
            look::button("fix", ButtonKind::Main, ControlSize::Regular, "Fix with an agent")
                .icon(Lucide::PencilSparkles)
                .off(editing),
        )
        .child(look::button("retry", ButtonKind::Outlined, ControlSize::Regular, "Retry").off(editing));
    let colors = look::colors(cx);
    let log = output(window, cx)
        .child(format!("$ {}", image_script::SIGNALS))
        .child(div().text_color(colors.error).child("error: failed to run custom build command for `prost-build`"))
        .child("Could not find `protoc`. Install the protobuf compiler.");
    v_flex()
        .gap(Space::Large)
        .child(v_flex().gap(Space::XSmall).child(title).child(div().text_color(colors.text_muted).child(impact)))
        .child(log_view(log, window, cx))
        .child(tools)
}
