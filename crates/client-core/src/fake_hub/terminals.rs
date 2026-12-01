//! Each call makes the terminal again from the world's bytes, so a picture's numbering and the rows asked for in it
//! agree.

use protocol::client::terminals::{TerminalBounds, TerminalRows, TerminalText};
use protocol::client::{ApiError, ClientResponse, ErrorCode, HubFrame};
use protocol::model::TerminalId;
use protocol::terminal::PictureSending;
use terminal_state::{Mirror, MirrorError};

use super::serve::{Answer, Outcome};
use super::world::{TerminalShows, World};

pub(super) fn pictures(world: &World, id: &TerminalId, subscription_id: u64) -> Result<Vec<HubFrame>, ApiError> {
    let mut mirror = mirror(world, id)?;
    let shown = mirror.shown().map_err(|e| failed(&e))?;
    let mut sending = PictureSending::default();
    let mut next = sending.next(shown, |number| mirror.history_row(number));
    let mut frames = Vec::new();
    while let Some(picture) = next {
        frames.push(HubFrame::TerminalPicture { subscription_id, picture });
        next = sending.rest();
    }
    Ok(frames)
}

pub(super) fn rows(world: &World, rows: &TerminalRows) -> Answer {
    let reply = mirror(world, &rows.id)?.history_rows(rows.numbering, rows.from, rows.count).map_err(|e| failed(&e))?;
    Ok(Outcome::reply(ClientResponse::TerminalRows(reply)))
}

pub(super) fn bounds(world: &World, bounds: &TerminalBounds) -> Answer {
    let reply = mirror(world, &bounds.id)?.bounds(bounds.numbering, bounds.at, bounds.of).map_err(|e| failed(&e))?;
    Ok(Outcome::reply(ClientResponse::TerminalBounds(reply)))
}

pub(super) fn text(world: &World, text: &TerminalText) -> Answer {
    let reply = mirror(world, &text.id)?.text(text.numbering, text.range, text.rectangle).map_err(|e| failed(&e))?;
    Ok(Outcome::reply(ClientResponse::TerminalText(reply)))
}

fn screen<'w>(world: &'w World, id: &TerminalId) -> Result<&'w TerminalShows, ApiError> {
    world
        .terminals
        .iter()
        .find(|(terminal, _)| terminal.id == *id)
        .map(|(_, screen)| screen)
        .ok_or_else(|| ApiError::new(ErrorCode::NotFound, format!("a fake hub has no terminal {id}")))
}

fn mirror(world: &World, id: &TerminalId) -> Result<Mirror, ApiError> {
    let screen = screen(world, id)?;
    let mut mirror = Mirror::new(screen.size).map_err(|e| failed(&e))?;
    mirror.write(&screen.bytes);
    Ok(mirror)
}

fn failed(e: &MirrorError) -> ApiError {
    ApiError::new(ErrorCode::Internal, format!("a fake hub couldn't read its terminal: {e}"))
}
