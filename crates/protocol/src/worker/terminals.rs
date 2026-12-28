//! The shells a workspace's terminals run. They live as long as their worker, so a hub that connects reads
//! [`Terminals::running`] to learn which it has.

use std::time::Duration;

use crate::client::ApiError;
use crate::model::TerminalId;
use crate::terminal::{
    Bounds, Numbering, RowNumber, TerminalBoundsReply, TerminalExit, TerminalFitReply, TerminalPicture, TerminalPoint,
    TerminalRange, TerminalRowsReply, TerminalSize, TerminalTextReply, Typed,
};

/// For a worker that does nothing slow before it answers. One that takes this long is stuck.
const ANSWER_WITHIN: Duration = Duration::from_secs(10);
/// Longer, since one that runs out of time leaves the terminal taking no more input until its worker dials again, and a
/// slow connection can hold a key up for a while.
const INPUT_WITHIN: Duration = Duration::from_secs(30);

/// What's typed, new sizes and the end of a terminal share this order.
pub struct TerminalInput;

impl rrpc::Domain for TerminalInput {
    type Key = TerminalId;

    const NAME: &'static str = "terminal-input";
}

#[rrpc::service]
pub trait Terminals {
    /// The shells that run, and then each that starts or ends, in order. One that starts and ends at once is told as
    /// both, unless the reader falls behind and begins again from the whole list.
    #[subscription]
    fn running() -> State<Vec<RunningTerminal>, TerminalChange>;

    /// What a terminal shows, for as long as it's read. The first frames make a whole picture, and the rest come at
    /// most about 60 a second. A program that writes faster than they're read is sent as what it shows by then.
    #[subscription]
    fn screen(terminal: TerminalId) -> Admission<Live<TerminalPicture, ScreenChange>, ApiError>;

    /// Answers once the shell runs. Starting one that runs already changes nothing.
    #[rpc(timeout = ANSWER_WITHIN)]
    fn start(request: TerminalStart) -> Command<Result<(), ApiError>>;

    /// Answers once the terminal has it, before its program reads it. Refused by one with too much still to take.
    #[rpc(timeout = INPUT_WITHIN, ordering = TerminalInput(request.terminal))]
    fn typed(request: TerminalTyped) -> Command<Result<(), ApiError>>;

    #[rpc(timeout = INPUT_WITHIN, ordering = TerminalInput(request.terminal))]
    fn fit(request: TerminalFit) -> Command<Result<TerminalFitReply, ApiError>>;

    /// Answers before the shell ends, which [`Terminals::running`] says. Ending one that's gone changes nothing.
    #[rpc(timeout = INPUT_WITHIN, ordering = TerminalInput(request.terminal))]
    fn stop(request: TerminalStop) -> Command<Result<(), ApiError>>;

    #[rpc(timeout = ANSWER_WITHIN)]
    fn rows(request: TerminalRows) -> Query<Result<TerminalRowsReply, ApiError>>;

    #[rpc(timeout = ANSWER_WITHIN)]
    fn bounds(request: TerminalBounds) -> Query<Result<TerminalBoundsReply, ApiError>>;

    /// `None` once the terminal no longer keeps the first of the rows asked for, or has numbered them again.
    #[rpc(timeout = ANSWER_WITHIN)]
    fn text(request: TerminalText) -> Query<Result<Option<TerminalTextReply>, ApiError>>;
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunningTerminal {
    #[n(1)]
    pub terminal: TerminalId,
    /// As [`TerminalStart::opened_at_ms`] gave it.
    #[n(2)]
    pub opened_at_ms: i64,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TerminalChange {
    #[n(1)]
    Started(#[n(1)] RunningTerminal),
    #[n(2)]
    Ended {
        #[n(1)]
        terminal: TerminalId,
        #[n(2)]
        exit: TerminalExit,
    },
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScreenChange {
    #[n(1)]
    Picture(#[n(1)] TerminalPicture),
    /// The shell has ended, and nothing comes after. [`TerminalChange::Ended`] says how.
    #[n(2)]
    Ended,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq)]
pub struct TerminalStart {
    #[n(1)]
    pub terminal: TerminalId,
    #[n(2)]
    pub size: TerminalSize,
    #[n(3)]
    pub cwd: String,
    #[n(4)]
    pub env: Vec<(String, String)>,
    /// By the hub's clock. The worker gives it back in [`RunningTerminal`], so a hub that takes over the worker orders
    /// its terminals by the same clock as the ones it opens itself.
    #[n(5)]
    pub opened_at_ms: i64,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq)]
pub struct TerminalTyped {
    #[n(1)]
    pub terminal: TerminalId,
    #[n(2)]
    pub typed: Typed,
}

/// Keeps the cells in `keep`, as [`TerminalFitReply`] says. The same size again starts no new numbering.
#[rrpc::message]
#[derive(Clone, Debug, PartialEq)]
pub struct TerminalFit {
    #[n(1)]
    pub terminal: TerminalId,
    #[n(2)]
    pub size: TerminalSize,
    #[n(3)]
    pub numbering: Numbering,
    #[n(4)]
    pub keep: Vec<TerminalPoint>,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq)]
pub struct TerminalStop {
    #[n(1)]
    pub terminal: TerminalId,
}

/// `count` from `from` on, or as many as come to [`MOST_ROWS`](crate::terminal::MOST_ROWS) or about a frame's worth,
/// whichever is fewer. A program can't write to history, so asking again gets the same. None while a full-screen
/// program is up, or once the terminal's rows are in another numbering.
#[rrpc::message]
#[derive(Clone, Debug, PartialEq)]
pub struct TerminalRows {
    #[n(1)]
    pub terminal: TerminalId,
    #[n(2)]
    pub numbering: Numbering,
    #[n(3)]
    pub from: RowNumber,
    #[n(4)]
    pub count: u32,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq)]
pub struct TerminalBounds {
    #[n(1)]
    pub terminal: TerminalId,
    #[n(2)]
    pub numbering: Numbering,
    #[n(3)]
    pub at: TerminalPoint,
    #[n(4)]
    pub of: Bounds,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq)]
pub struct TerminalText {
    #[n(1)]
    pub terminal: TerminalId,
    #[n(2)]
    pub numbering: Numbering,
    #[n(3)]
    pub range: TerminalRange,
    #[n(4)]
    pub rectangle: bool,
}
