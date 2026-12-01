//! The hub keeps nothing older than the rows that have left the screen since it was sent them, since the history is the
//! worker's, and a client asks it for history by number.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use parking_lot::Mutex;
use protocol::terminal::{
    Numbering, RowJson, RowNumber, ScreenState, Shown, TerminalCursor, TerminalExit, TerminalPicture, TerminalSize,
};
use tokio::sync::watch;

/// The most rows that have left the screen the hub keeps, and the most bytes of them, which is a few screens of the
/// largest, so a client that's a few pictures behind isn't told to let go of its history. One further behind lets go,
/// and asks the worker for what it scrolls back to.
const MOST_KEPT_ROWS: usize = 1_000;
const MOST_KEPT_BYTES: usize = 8 * 1024 * 1024;

#[derive(Clone, Debug, Default)]
pub(crate) struct Watched {
    pub(crate) shown: Option<Arc<Shown>>,
    pub(crate) exited: Option<TerminalExit>,
}

#[derive(Debug, Default)]
pub(crate) struct Kept {
    numbering: Option<Numbering>,
    rows: BTreeMap<RowNumber, RowJson>,
    bytes: usize,
}

impl Kept {
    pub(crate) fn row(&self, numbering: Numbering, number: RowNumber) -> Option<RowJson> {
        (self.numbering == Some(numbering)).then(|| self.rows.get(&number).cloned()).flatten()
    }

    fn clear(&mut self, numbering: Option<Numbering>) {
        *self = Self { numbering, ..Self::default() };
    }

    fn keep(&mut self, number: RowNumber, row: RowJson) {
        self.bytes += row.len();
        if let Some(was) = self.rows.insert(number, row) {
            self.bytes -= was.len();
        }
        while self.rows.len() > MOST_KEPT_ROWS || self.bytes > MOST_KEPT_BYTES {
            let Some((_, oldest)) = self.rows.pop_first() else { break };
            self.bytes -= oldest.len();
        }
    }

    fn let_go_before(&mut self, number: RowNumber) {
        let kept = self.rows.split_off(&number);
        let gone = std::mem::replace(&mut self.rows, kept);
        self.bytes -= gone.values().map(RowJson::len).sum::<usize>();
    }
}

#[derive(Debug)]
struct Gathering {
    numbering: Numbering,
    size: TerminalSize,
    top: RowNumber,
    fresh: bool,
    rows: HashMap<RowNumber, RowJson>,
}

impl Gathering {
    fn of(picture: &TerminalPicture) -> Self {
        let (numbering, size, top, fresh) = (picture.numbering, picture.size, picture.top, picture.fresh);
        Self { numbering, size, top, fresh, rows: HashMap::new() }
    }

    fn is_of(&self, picture: &TerminalPicture) -> bool {
        (self.numbering, self.size, self.top, self.fresh)
            == (picture.numbering, picture.size, picture.top, picture.fresh)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Incomplete;

/// Whether the copy is of the worker's pictures as they are now, which begin again with a fresh one each time the
/// worker is asked to watch. What comes before that fresh picture is for a watch that ended.
#[derive(Debug, PartialEq, Eq)]
enum Fresh {
    ToAsk,
    Asked,
    Taken,
}

pub(crate) struct Copy {
    fresh: Fresh,
    gathering: Option<Gathering>,
    newest: watch::Sender<Watched>,
    kept: Arc<Mutex<Kept>>,
}

impl Default for Copy {
    fn default() -> Self {
        let (newest, kept) = (watch::Sender::new(Watched::default()), Arc::default());
        Self { fresh: Fresh::ToAsk, gathering: None, newest, kept }
    }
}

impl Copy {
    pub(crate) fn watched(&self) -> watch::Receiver<Watched> {
        self.newest.subscribe()
    }

    pub(crate) fn kept(&self) -> Arc<Mutex<Kept>> {
        self.kept.clone()
    }

    pub(crate) fn wants_fresh(&self) -> bool {
        self.fresh == Fresh::ToAsk
    }

    pub(crate) fn asked(&mut self) {
        self.fresh = Fresh::Asked;
        self.gathering = None;
    }

    fn ask_again(&mut self) {
        self.fresh = Fresh::ToAsk;
        self.gathering = None;
    }

    pub(crate) fn clear(&mut self) {
        self.ask_again();
        self.kept.lock().clear(None);
        self.newest.send_modify(|watched| watched.shown = None);
    }

    pub(crate) fn exited(&self, exit: TerminalExit) {
        self.newest.send_modify(|watched| watched.exited = Some(exit));
    }

    /// A picture that lacks a row the hub doesn't have is `Incomplete`, after which the worker is to be asked for a
    /// fresh one.
    pub(crate) fn take(&mut self, picture: TerminalPicture) -> Result<(), Incomplete> {
        if picture.fresh {
            self.fresh = Fresh::Taken;
        } else if self.fresh != Fresh::Taken {
            return Ok(());
        }
        let mut gathering = match self.gathering.take() {
            Some(gathering) if gathering.is_of(&picture) => gathering,
            Some(_) | None => Gathering::of(&picture),
        };
        let TerminalPicture { rows, whole, kept_from, first, cursor, state, .. } = picture;
        for run in rows {
            gathering.rows.extend((run.from.get()..).map(RowNumber::new).zip(run.rows));
        }
        if !whole {
            self.gathering = Some(gathering);
            return Ok(());
        }
        let newest = self.newest.borrow().shown.clone();
        let base = newest
            .filter(|base| !gathering.fresh && (base.numbering, base.size) == (gathering.numbering, gathering.size));
        let Some(shown) = screen(gathering, base.as_deref(), Ending { first, cursor, state }) else {
            self.ask_again();
            return Err(Incomplete);
        };
        self.keep_what_left(base.as_deref(), &shown, kept_from);
        self.newest.send_modify(|watched| watched.shown = Some(Arc::new(shown)));
        Ok(())
    }

    fn keep_what_left(&self, before: Option<&Shown>, now: &Shown, kept_from: RowNumber) {
        let mut kept = self.kept.lock();
        if kept.numbering != Some(now.numbering) || before.is_none() {
            kept.clear(Some(now.numbering));
        }
        kept.let_go_before(kept_from.max(now.first));
        let Some(before) = before else { return };
        for (number, row) in (before.top.get()..).map(RowNumber::new).zip(&before.rows) {
            if number >= now.top {
                break;
            }
            if number >= kept_from {
                kept.keep(number, row.clone());
            }
        }
    }
}

struct Ending {
    first: RowNumber,
    cursor: Option<TerminalCursor>,
    state: Option<ScreenState>,
}

/// The screen made of the rows gathered and those of `base` they didn't send, or `None` if a row or the state is in
/// neither.
fn screen(mut gathering: Gathering, base: Option<&Shown>, ending: Ending) -> Option<Shown> {
    let rows = (gathering.top.get()..gathering.top.get() + u64::from(gathering.size.rows))
        .map(RowNumber::new)
        .map(|number| gathering.rows.remove(&number).or_else(|| base.and_then(|base| held(base, number))))
        .collect::<Option<Vec<_>>>()?;
    let state = ending.state.or_else(|| base.map(|base| base.state.clone()))?;
    Some(Shown {
        numbering: gathering.numbering,
        size: gathering.size,
        top: gathering.top,
        first: ending.first,
        rows,
        cursor: ending.cursor,
        state,
    })
}

fn held(shown: &Shown, number: RowNumber) -> Option<RowJson> {
    let at = usize::try_from(number.get().checked_sub(shown.top.get())?).ok()?;
    shown.rows.get(at).cloned()
}
