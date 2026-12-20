use std::ops::Range;
use std::sync::Arc;

use parking_lot::Mutex;
use protocol::event::SessionEvent;
use protocol::find::Needle;
use protocol::model::SessionId;

use super::super::{View, read_range};
use crate::client::follow::Teller;
use crate::session_log::Position;
use crate::{ClientError, Connection, Result};

/// The most events read at once, well within what a log holds.
pub(super) const LONGEST: usize = 1000;

#[derive(Default)]
pub(in super::super) struct Searches {
    /// Held while the hub is asked, so it's asked one search at a time, and one that's gone by its turn isn't asked.
    pub(super) asking: Mutex<()>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Searched {
    Underway,
    /// Every event that holds the needle is in the log, or has been read and taken.
    Done,
    TooShort,
    Failed,
}

#[derive(Debug)]
pub struct Stretch {
    /// Oldest first.
    pub events: Vec<SessionEvent>,
    /// Candidates in the stored text. The view also checks any labels it draws itself.
    pub holding: Vec<Position>,
}

/// Runs on its own thread, which stops once this has gone.
pub struct Search {
    pub(super) progress: Arc<Mutex<Progress>>,
    pub(super) stretches: flume::Receiver<Stretch>,
}

pub(super) struct Progress {
    pub(super) searched: Searched,
    pub(super) error: Option<ClientError>,
}

impl Search {
    /// One character is in nearly every event, so the hub would name them all, and the whole chat would be read.
    pub const SHORTEST: usize = 2;

    pub(in super::super) fn finished(searched: Searched) -> Self {
        let (_, stretches) = flume::bounded(1);
        Self { progress: Arc::new(Mutex::new(Progress { searched, error: None })), stretches }
    }

    pub(in super::super) fn failed(error: ClientError) -> Self {
        let (_, stretches) = flume::bounded(1);
        Self { progress: Arc::new(Mutex::new(Progress { searched: Searched::Failed, error: Some(error) })), stretches }
    }

    /// It's done once the last stretch has been taken.
    pub fn searched(&self) -> Searched {
        let searched = self.progress.lock().searched;
        // It says it's done after it has sent the last stretch, so a stretch still here is seen.
        if searched == Searched::Done && !self.stretches.is_empty() { Searched::Underway } else { searched }
    }

    /// The one after is read while this one waits, and no further, so a search holds at most two.
    pub fn take(&self) -> Option<Stretch> {
        self.stretches.try_recv().ok()
    }

    pub fn take_error(&self) -> Option<ClientError> {
        self.progress.lock().error.take()
    }
}

pub(in super::super) struct Asking {
    pub(in super::super) session_id: SessionId,
    pub(in super::super) view: View,
    pub(in super::super) needle: Needle,
    /// How many places either side of each event it names are read with it.
    pub(in super::super) around: usize,
    pub(in super::super) missing: Option<Vec<Range<usize>>>,
}

pub(in super::super) struct Job {
    pub(super) connection: Connection,
    pub(super) asking: Asking,
    pub(super) searches: Arc<Searches>,
    pub(super) progress: Arc<Mutex<Progress>>,
    pub(super) stretches: flume::Sender<Stretch>,
    pub(super) teller: Teller,
}

impl Job {
    pub(in super::super) fn start(
        connection: &Connection,
        asking: Asking,
        searches: &Arc<Searches>,
        teller: Teller,
    ) -> Search {
        let progress = Arc::new(Mutex::new(Progress { searched: Searched::Underway, error: None }));
        let (sender, stretches) = flume::bounded(1);
        let job = Job {
            connection: connection.clone(),
            asking,
            searches: searches.clone(),
            progress: progress.clone(),
            stretches: sender,
            teller,
        };
        if let Err(e) = std::thread::Builder::new().name("search hub".to_string()).spawn(move || job.run()) {
            *progress.lock() = Progress { searched: Searched::Failed, error: Some(ClientError::Io(e)) };
        }
        Search { progress, stretches }
    }

    pub(super) fn run(self) {
        let searched = self.search().unwrap_or_else(|e| {
            self.progress.lock().error = Some(e);
            Searched::Failed
        });
        self.progress.lock().searched = searched;
        self.teller.tell();
    }

    /// Once the search has gone it stops, saying it's still underway, since there's nobody to hear.
    pub(super) fn search(&self) -> Result<Searched> {
        let Asking { session_id, view, needle, around, missing } = &self.asking;
        if let Some(ranges) = missing {
            let around = (*around).min((LONGEST - 1) / 2);
            let size = LONGEST - 2 * around;
            for rows in ranges {
                for start in rows.clone().step_by(size) {
                    let end = (start + size).min(rows.end);
                    let range = Position::of_rows(start.saturating_sub(around)..end + around);
                    if !self.read(range, None)? {
                        return Ok(Searched::Underway);
                    }
                }
            }
            return Ok(Searched::Done);
        }
        let found = {
            let _turn = self.searches.asking.lock();
            if self.gone() {
                return Ok(Searched::Underway);
            }
            self.connection.session_find(session_id, view.subagent(), needle.query())?
        };
        // A search reads by place, so the places the hub names are the positions in the log.
        let positions: Vec<Position> = found.places.iter().copied().map(Position::of_place).collect();
        for (range, holding) in stretches(&positions, *around) {
            if !self.read(range, Some(holding))? {
                return Ok(Searched::Underway);
            }
        }
        Ok(Searched::Done)
    }

    fn read(&self, range: Range<Position>, holding: Option<Vec<Position>>) -> Result<bool> {
        let asking = &self.asking;
        let events = {
            let _turn = self.searches.asking.lock();
            if self.gone() {
                return Ok(false);
            }
            read_range(&self.connection, &asking.session_id, &asking.view, range)?
        };
        let holding = holding.unwrap_or_else(|| {
            events.iter().filter(|e| asking.needle.is_in_event(&e.body)).map(Position::of).collect()
        });
        // It waits here while the last one is still to be taken.
        if self.stretches.send(Stretch { events, holding }).is_err() {
            return Ok(false);
        }
        self.teller.tell();
        Ok(true)
    }

    pub(super) fn gone(&self) -> bool {
        self.stretches.is_disconnected()
    }
}

/// Oldest first, and none longer than [`LONGEST`]. Where a run is too long for one, the next starts back far enough
/// that each event is read with everything around it.
pub(super) fn stretches(positions: &[Position], around: usize) -> Vec<(Range<Position>, Vec<Position>)> {
    let around = around.min((LONGEST - 1) / 2);
    let mut out: Vec<(Range<usize>, Vec<Position>)> = Vec::new();
    for (&position, row) in positions.iter().filter_map(|position| Some((position, position.row()?))) {
        let (start, end) = (row.saturating_sub(around), row + around + 1);
        match out.last_mut() {
            Some((rows, holding)) if start <= rows.end && end - rows.start <= LONGEST => {
                rows.end = end;
                holding.push(position);
            }
            Some(_) | None => out.push((start..end, vec![position])),
        }
    }
    out.into_iter().map(|(rows, holding)| (Position::of_rows(rows), holding)).collect()
}
