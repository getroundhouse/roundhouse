use protocol::capability::approvals::Asks;
use protocol::client::reader::{Body, Command, CommandState, Ended, Item};
use protocol::computer::Asked;
use protocol::event::{CommandEnd, EventBody, Printed};
use protocol::model::{ClientDevice, CommandId};

use super::Link;

/// The most a line quotes of a short result.
const RESULT_CHARS: usize = 60;
/// Output can be one line however long.
const REASON_CHARS: usize = 300;

pub(super) fn asked(id: &CommandId, on: &ClientDevice, command: &str) -> Body {
    Body::Command(Box::new(Command {
        id: id.clone(),
        on: on.clone(),
        command: command.to_owned(),
        folder: None,
        state: CommandState::Starting,
    }))
}

/// Links come in the order they were recorded, so the last says how the command stands.
pub(super) fn apply(item: &mut Item, link: &Link<'_>) {
    let Body::Command(command) = &mut item.body else { return };
    if let EventBody::ApprovalRequested { approval_id, request, .. } = link.event {
        if let Asks::Computer { request } = &request.asks
            && let Asked::Run { cwd, .. } = &request.asked
        {
            command.folder = Some(cwd.clone());
        }
        command.state = CommandState::Asked { approval: approval_id.clone() };
    } else if let EventBody::CommandStarted { folder, .. } = link.event {
        command.folder = Some(folder.clone());
        command.state = CommandState::Running;
    } else if let EventBody::CommandEnded { end, printed, .. } = link.event {
        command.state = CommandState::Ended(Box::new(Ended {
            source: link.source,
            end: end.clone(),
            quoted: quoted(end, printed),
            output: together(printed),
            truncated: printed.truncated,
        }));
    }
}

/// Read here, since a client can have only the start of a long output.
fn quoted(end: &CommandEnd, Printed { stdout, stderr, .. }: &Printed) -> Option<String> {
    let CommandEnd::Exited { status } = end else { return None };
    if *status == 0 {
        let result = stdout.trim();
        let short = stderr.is_empty() && !result.contains('\n') && result.chars().count() <= RESULT_CHARS;
        return (short && !result.is_empty()).then(|| result.to_owned());
    }
    let why = [stderr, stdout].into_iter().flat_map(|printed| printed.lines()).map(str::trim);
    why.filter(|line| !line.is_empty()).map(|line| line.chars().take(REASON_CHARS).collect()).next()
}

fn together(Printed { stdout, stderr, .. }: &Printed) -> String {
    match (stdout.as_str(), stderr.as_str()) {
        ("", printed) | (printed, "") => printed.to_owned(),
        (out, err) => format!("{}\n{err}", out.trim_end_matches('\n')),
    }
}
