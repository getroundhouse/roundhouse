use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{App, Div, IntoElement as _, ParentElement as _, Styled as _, Window, div};
use look::on_boards::Undecided;
use look::{ButtonKind, ControlSize, Space, Strength, Type, Typeset as _};

use super::image_script::{BUILD, COMPILER, INSTALL, SIGNALS};
use super::provider::lines;
use crate::on_boards::Approval;

#[derive(Clone, Copy)]
pub enum ImageChange {
    SetUp,
    AddScript,
    FixFirst,
    Fix,
}

#[derive(Clone, Copy)]
pub enum Reason {
    InReview,
    InChat,
}

impl ImageChange {
    fn question(self) -> &'static str {
        match self {
            Self::SetUp => "Save a script and build the first base image?",
            Self::AddScript => "Add a script and rebuild the base image?",
            Self::FixFirst => "Save the fix and retry the first build?",
            Self::Fix => "Save this script and rebuild the base image?",
        }
    }

    fn reason(self) -> &'static str {
        match self {
            Self::SetUp | Self::AddScript => {
                "I’d build both Rust repositories once so new workspaces can reuse the compiled files."
            }
            Self::FixFirst | Self::Fix => {
                "The signals build needs protoc. I’d install it before building either repository."
            }
        }
    }

    fn effect(self) -> &'static str {
        match self {
            Self::SetUp => {
                "Roundhouse saves this script for future builds and starts the first build now.\nNew workspaces on this provider wait until the image is ready."
            }
            Self::FixFirst => {
                "Roundhouse saves this script for future builds and retries the first build now.\nNew workspaces on this provider cannot start until a build succeeds."
            }
            Self::Fix | Self::AddScript => {
                "Roundhouse saves this script for future builds and starts a rebuild now.\nNew workspaces keep using the current image until the rebuild succeeds."
            }
        }
    }

    fn action(self) -> &'static str {
        match self {
            Self::SetUp => "Save and build",
            Self::FixFirst => "Save and retry",
            Self::Fix | Self::AddScript => "Save and rebuild",
        }
    }
}

pub fn project_image_approval(change: ImageChange, reason: Reason) -> Undecided {
    Undecided::new(move |window, cx| {
        let request = Approval {
            icon: Lucide::FilePen,
            question: change.question(),
            target: &[
                ("Project", "roundhouse"),
                ("Machine provider", "Linux sandbox · Microsandbox"),
                ("Hub", "Mac Studio"),
            ],
            reason: match reason {
                Reason::InReview => Some(("Why Claude is asking", change.reason())),
                Reason::InChat => None,
            },
            input: proposed_script(change, window, cx),
            effect: Some(change.effect()),
            controls: confirm(change.action(), window, cx),
        };
        match reason {
            Reason::InReview => request.into_any_element(),
            Reason::InChat => v_flex()
                .gap(Space::Large)
                .child(div().typeset(Type::Body, window).child(change.reason()))
                .child(request)
                .into_any_element(),
        }
    })
}

fn proposed_script(change: ImageChange, window: &Window, cx: &App) -> Div {
    let colors = look::colors(cx);
    let (compared, added) = match change {
        ImageChange::SetUp | ImageChange::AddScript => ("New script", "4 lines added"),
        ImageChange::Fix | ImageChange::FixFirst => ("Saved → Proposed", "1 line added"),
    };
    let heading = h_flex()
        .gap(Space::Medium)
        .child(div().emphasis().child("Base image script in project settings"))
        .child(div().typeset(Type::Detail, window).text_color(colors.text_muted).child(compared))
        .child(div().ml_auto().typeset(Type::Detail, window).text_color(colors.added).child(added));
    let row = |number: usize, text: &'static str, new: bool| {
        let number = div().text_color(colors.text_faint).child(number.to_string());
        let line = h_flex().px(Space::Small).gap(Space::Medium).child(number);
        if new {
            line.bg(Strength::XSoft.of(colors.added)).text_color(colors.added).child("+").child(text)
        } else {
            line.text_color(colors.text_muted).child(" ").child(text)
        }
    };
    let script = lines(window, cx);
    let script = match change {
        ImageChange::SetUp | ImageChange::AddScript => script.children(
            ["set -e", INSTALL, BUILD, SIGNALS].into_iter().enumerate().map(|(i, text)| row(i + 1, text, true)),
        ),
        ImageChange::Fix | ImageChange::FixFirst => script
            .child(row(1, "set -e", false))
            .child(row(2, INSTALL, false))
            .child(row(3, COMPILER, true))
            .child(row(4, BUILD, false))
            .child(row(5, SIGNALS, false)),
    };
    v_flex().gap(Space::Small).child(heading).child(script)
}

fn confirm(verb: &'static str, window: &Window, cx: &App) -> Div {
    let once = div()
        .typeset(Type::Detail, window)
        .text_color(look::colors(cx).text_muted)
        .child("Agents must ask again to change this script.");
    h_flex()
        .gap(Space::Small)
        .child(once)
        .child(div().flex_1())
        .child(look::button("deny", ButtonKind::Outlined, ControlSize::Regular, "Deny"))
        .child(look::on_boards::main_action(look::button("allow", ButtonKind::Main, ControlSize::Regular, verb)))
}
