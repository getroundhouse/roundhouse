//! A request names the destination only when you review it on another device.

use std::rc::Rc;

use gpui_kit::component::v_flex;
use gpui_kit::{App, Div, IntoElement, ParentElement as _, Window};
use look::on_boards::Undecided;
use look::{Type, Typeset as _};

use crate::call_line;
use crate::rows::computer::{COMMAND_ICON, CommandRequest, Context, Destination, Opened, Standing, standing};
use crate::rows::{block, denied_line, failed_line};

const VERSION: &str = "xcodebuild -version";

#[derive(Clone, Copy)]
pub enum Computer {
    MacBook,
    Mini,
}

impl Computer {
    fn name(self) -> &'static str {
        match self {
            Self::MacBook => "MacBook Pro",
            Self::Mini => "Mac mini",
        }
    }

    fn version(self) -> &'static str {
        match self {
            Self::MacBook => "Xcode 26.2",
            Self::Mini => "Xcode 26.1",
        }
    }
}

#[derive(Clone, Copy)]
pub enum CommandReview {
    Standard,
    Details,
    LongCommand,
}

/// Where the request is being read, regardless of where the prompt was sent.
#[derive(Clone, Copy)]
pub enum RequestView {
    Local,
    Remote,
}

fn context(details: bool) -> Context {
    Context {
        key: 0,
        agent: "Claude".into(),
        reason: "Claude wants to check the Xcode version.".into(),
        hub: "Mac Studio".into(),
        prompt_from: Some("MacBook Pro".into()),
        details,
        answering: false,
        press: Rc::new(|_, _| {}),
    }
}

pub fn computer_request(computer: Computer, view: RequestView, review: CommandReview) -> Undecided {
    Undecided::new(move |window, cx| {
        let command = match review {
            CommandReview::LongCommand => {
                "xcodebuild -project SignalBox.xcodeproj -scheme SignalBox -configuration Debug -showBuildSettings"
            }
            CommandReview::Standard | CommandReview::Details => VERSION,
        };
        let context = context(matches!(review, CommandReview::Details));
        let name = computer.name().into();
        let on = match view {
            RequestView::Local => Destination::Here(name),
            RequestView::Remote => Destination::Remote(name),
        };
        CommandRequest { context, on, command: command.into_any_element(), folder: "/Users/ada".into() }
            .draw(window, cx)
            .into_any_element()
    })
}

#[derive(Clone, Copy)]
pub enum ComputerStep {
    Running,
    Version,
    Allowed,
    Revoked,
    Denied,
    Expired,
    Interrupted,
}

pub fn computer_step(computer: Computer, step: ComputerStep) -> Undecided {
    Undecided::new(move |window, cx| {
        let name = computer.name();
        let line = |title| call_line(name, COMMAND_ICON, title).pill(VERSION);
        let request = line(format!("Run on {name}"));
        let group = v_flex().typeset(Type::Body, window);
        match step {
            ComputerStep::Running => line(format!("Running on {name}")).into_any_element(),
            ComputerStep::Version => line(format!("Ran on {name}")).set_apart(computer.version()).into_any_element(),
            ComputerStep::Allowed | ComputerStep::Revoked => group
                .child(call_line(name, COMMAND_ICON, format!("Ran on {name}")).open(true))
                .child(details(computer, matches!(step, ComputerStep::Allowed), window, cx))
                .into_any_element(),
            ComputerStep::Denied => {
                group.child(request).child(denied_line(None, None::<Div>, window, cx)).into_any_element()
            }
            ComputerStep::Expired => group
                .child(request)
                .child(failed_line("Didn’t run", "Disconnected before approval", window, cx))
                .into_any_element(),
            ComputerStep::Interrupted => group
                .child(request)
                .child(failed_line("Connection lost", "The command started. Its result is unknown.", window, cx))
                .into_any_element(),
        }
    })
}

fn details(computer: Computer, allowed: bool, window: &Window, cx: &App) -> Div {
    let text = look::colors(cx).text;
    let printed =
        |id: &'static str, words: &'static str| block::printed(&id.into(), words.into_any_element(), text, window, cx);
    let stands = if allowed { Standing::Allowed } else { Standing::Revoked };
    Opened {
        folder: Some("/Users/ada".into()),
        command: printed("command", VERSION),
        output: Some(("Output", printed("output", computer.version()))),
        access: Some(standing("revoke", computer.name(), stands, |_, _| {}, window, cx).into_any_element()),
    }
    .draw(window, cx)
}
