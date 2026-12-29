use gpui_kit::{AnyElement, App, IntoElement as _, ParentElement as _, Styled as _, Window, div};
use look::Typeset as _;
use protocol::client::reader::Item;
use protocol::event::{ExitReason, NoticeLevel, SETUP_WARNING};
use protocol::model::Seq;

use super::{Shared, empty, from_blocks, marked_line, muted_line, row};
use crate::find::{FindLook, Part};
use crate::item_key::ItemKey;
use crate::texts::{TextAt, Written};

pub(super) fn agent_exited(
    seq: Seq,
    reason: ExitReason,
    stderr_tail: &[String],
    find: &FindLook,
    window: &Window,
    cx: &App,
) -> AnyElement {
    match reason {
        ExitReason::Requested => empty(),
        ExitReason::HubRestart => {
            muted_line("The app restarted while the agent was working. Send a message to continue.", window, cx)
        }
        ExitReason::WorkerLost | ExitReason::Unexpected | ExitReason::StartFailed | ExitReason::Unknown => {
            const STOPPED: &str = "The agent stopped unexpectedly. ";
            let printed = ::transcript::exit_output(reason, stderr_tail).unwrap_or_default();
            let marks = find.marks(&(ItemKey::Event(seq, 0), Part::Exit), printed).moved(STOPPED.len());
            marked_line(format!("{STOPPED}{printed}"), &marks, look::colors(cx).stopped, window)
        }
    }
}

/// It's Markdown, as what the CLI says can be, such as the model it was set to, in code.
pub(super) fn notice(
    item: &Item,
    level: NoticeLevel,
    message: &str,
    shared: &Shared,
    find: &FindLook,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let seq = item.order.id.seq;
    let id = (ItemKey::Event(seq, 0), Part::Notice);
    // Desktop replaces the hub's advisory with live controls. Find and archives still show the saved event.
    if level == NoticeLevel::Warning
        && item.run.is_none()
        && message == SETUP_WARNING
        && !shared.read_only
        && look::Reach::of(window) == look::Reach::Desk
        && find.marks(&id, message).is_empty()
    {
        return empty();
    }
    let colors = look::colors(cx);
    let color = match level {
        NoticeLevel::Error => colors.error,
        NoticeLevel::Warning => colors.warning,
        NoticeLevel::Info | NoticeLevel::Unknown => colors.text_muted,
    };
    let said =
        from_blocks(&Written::found(TextAt::only(seq, 0), &id, find, message), crate::texts::Draws::default(), shared);
    row().child(div().typeset(look::Type::Body, window).text_color(color).child(said)).into_any_element()
}
