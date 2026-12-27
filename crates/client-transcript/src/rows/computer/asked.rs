//! Reads a request in the chat's record into the card that asks it.

use std::rc::Rc;

use client_ui::{Response, TranscriptCard};
use gpui_kit::assets::IconName;
use gpui_kit::{AnyElement, App, IntoElement as _, ParentElement as _, SharedString, Window, div};
use protocol::capability::approvals::Asks;
use protocol::client::reader::Body;
use protocol::computer::{Asked, ComputerRequest};
use protocol::model::{ApprovalId, Seq};
use protocol::short_text::nothing_hidden;

use super::request::{CommandRequest, Context, Destination, OnPress, Press};
use crate::find::{self, FindLook, Marks, Part};
use crate::folds::Fold;
use crate::item_key::ItemKey;
use crate::rows::around::{Around, Asking};
use crate::rows::tools::Toggle;
use crate::rows::{InRow, Shared, block, empty, row};
use crate::selection::Pieces;

fn read(body: &Body) -> Option<(&ApprovalId, &ComputerRequest, Option<&str>)> {
    let Body::ApprovalRequested { approval_id, request, .. } = body else { return None };
    let Asks::Computer { request: asked } = &request.asks else { return None };
    Some((approval_id, asked, request.why.as_deref()))
}

pub(crate) fn is_request(body: &Body) -> bool {
    read(body).is_some()
}

pub(crate) fn asked(body: &Body) -> Option<&Asked> {
    read(body).map(|(_, request, _)| &request.asked)
}

/// The name of the client whose ID is `id`, if this request is for it.
pub(crate) fn computer_named<'a>(body: &'a Body, id: &str) -> Option<&'a str> {
    asked(body)?.client().filter(|device| device.id.as_str() == id).map(|device| device.name.as_str())
}

/// What a request asks, in a line for when its card isn't in view.
pub(crate) fn in_a_line(body: &Body) -> Option<String> {
    let (_, request, _) = read(body)?;
    Some(match &request.asked {
        Asked::Run { on, command, .. } => format!("Run {} on {}", nothing_hidden(command), on.name),
        Asked::Unknown => "Use a computer".into(),
    })
}

/// Nothing once it's settled, since the agent's step says what came of it.
pub(in crate::rows) fn card(
    seq: Seq,
    body: &Body,
    around: &Around,
    shared: &Shared,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let Some((id, request, why)) = read(body).filter(|_| around.approval_open()) else { return empty() };
    let agent = around.agent.clone().unwrap_or_else(|| "The agent".into());
    let context = Context {
        key: seq.get(),
        agent,
        reason: nothing_hidden(why.unwrap_or_default()).into_owned().into(),
        hub: request.hub.clone().into(),
        prompt_from: request.prompt_from.as_ref().map(|device| device.name.clone().into()),
        details: around.open,
        answering: around.approval == Asking::Answering,
        press: pressing(seq, id, around.open, shared),
    };
    let card = match &request.asked {
        Asked::Run { on, command, cwd } => CommandRequest {
            context,
            on: if shared.hub.device().as_ref() == Some(&on.id) {
                Destination::Here(on.name.clone().into())
            } else {
                Destination::Remote(on.name.clone().into())
            },
            command: whole_command(seq, command, shared),
            folder: plain(cwd),
        }
        .draw(window, cx),
        Asked::Unknown => TranscriptCard {
            icon: IconName::Terminal,
            title: "Use a computer?".into(),
            body: div().child("Update Roundhouse to see what this asks for, or answer on another device."),
            response: Response::Waiting(context.only_deny()),
        },
    };
    row().child(card).into_any_element()
}

fn plain(text: &str) -> SharedString {
    nothing_hidden(text).into_owned().into()
}

fn pressing(seq: Seq, id: &ApprovalId, open: bool, shared: &Shared) -> OnPress {
    let (this, id) = (shared.this.clone(), id.clone());
    Rc::new(move |press, cx| {
        let _ = this.update(cx, |t, cx| match press {
            Press::Answer(answer) => t.answer_computer(seq, id.clone(), answer, cx),
            Press::Details => t.set_open(seq, ItemKey::Event(seq, 0), Fold::Output, !open, cx),
        });
    })
}

/// All of it can be read and selected, however long it is, before it's allowed.
fn whole_command(seq: Seq, command: &str, shared: &Shared) -> AnyElement {
    let (key, find) = (ItemKey::Event(seq, 0), FindLook::default());
    let toggle = Toggle {
        seq,
        excerpt: false,
        background: None,
        key: &key,
        fold: Fold::Output,
        open: true,
        shared,
        find: &find,
        in_row: InRow::Own(0),
    };
    let (id, said) = (key.element("command"), plain(command));
    let (drawn, layout) = find::marked_with_layout(said.clone(), &Marks::default(), &[], Some(block::scroll_id(&id)));
    let selectable = block::selectable(&toggle, Part::Command, &id, drawn, said, Pieces::whole(layout));
    block::scrolling(&shared.selection, &id, selectable).into_any_element()
}
