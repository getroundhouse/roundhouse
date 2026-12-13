use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{App, Div, IntoElement as _, ParentElement as _, Styled as _, Window, div};
use look::on_boards::Undecided;
use look::{ButtonKind, ControlSize, Space, Type, Typeset as _};

use super::Build;

pub(super) const INSTALL: &str = "(cd roundhouse && tools/sandbox/install.sh)";
pub(super) const COMPILER: &str = "sudo apt-get install -y protobuf-compiler";
pub(super) const BUILD: &str = "(cd roundhouse && cargo build --locked)";
pub(super) const SIGNALS: &str = "(cd signals && cargo build --locked)";

fn editor(build: Build) -> Undecided {
    Undecided::new(move |window, cx| {
        let mut lines = vec!["set -e", INSTALL];
        if build.with_compiler() {
            lines.push(COMPILER);
        }
        lines.extend([BUILD, SIGNALS]);
        let state = crate::script::shell_editor(lines.join("\n"), window, cx);
        crate::script::shell_field(&state, build == Build::Editing, window, cx).into_any_element()
    })
}

pub(super) fn script(build: Build, window: &Window, cx: &App) -> Div {
    let heading = h_flex()
        .justify_between()
        .child(div().typeset(Type::Heading, window).child("Image script"))
        .children(build.ready().then(|| {
            look::button("agent", ButtonKind::Quiet, ControlSize::Small, "Edit with an agent")
                .icon(Lucide::PencilSparkles)
        }));
    let folder = div()
        .text_color(look::colors(cx).text_muted)
        .child("Runs once per build in the folder containing roundhouse/ and signals/.");
    let mut body =
        v_flex().gap(Space::Medium).child(v_flex().gap(Space::Small).child(heading).child(folder)).child(editor(build));
    if build == Build::Editing {
        let unsaved =
            div().typeset(Type::Detail, window).text_color(look::colors(cx).text_muted).child("Unsaved changes");
        let actions = h_flex()
            .gap(Space::Small)
            .child(unsaved)
            .child(div().flex_1())
            .child(look::button("discard", ButtonKind::Quiet, ControlSize::Regular, "Discard"))
            .child(look::button("save", ButtonKind::Main, ControlSize::Regular, "Save and rebuild"));
        body = body.child(actions);
    }
    body
}
