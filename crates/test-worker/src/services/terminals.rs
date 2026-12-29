use protocol::client::ApiError;
use protocol::model::TerminalId;
use protocol::terminal::{
    TerminalBoundsReply, TerminalExit, TerminalFitReply, TerminalPicture, TerminalRowsReply, TerminalTextReply,
};
use protocol::worker::terminals::{
    RunningTerminal, ScreenChange, TerminalBounds, TerminalChange, TerminalFit, TerminalRows, TerminalStart,
    TerminalStop, TerminalText, TerminalTyped, Terminals,
};
use rrpc::{Admission, Change, Context, Error, Feed, HandlerResult};

use crate::calls::calls;
use crate::serve::Serves;
use crate::terminals::{Screen, TerminalShows};

calls! {
    TerminalStart => (),
    TerminalTyped => (),
    TerminalFit => TerminalFitReply,
    TerminalStop => (),
    TerminalRows => TerminalRowsReply,
    TerminalBounds => TerminalBoundsReply,
    TerminalText => Option<TerminalTextReply>,
}

type ScreenFeed = Feed<TerminalPicture, ScreenChange>;

fn follow(first: TerminalPicture, mut screen: Screen) -> ScreenFeed {
    let through = screen.sent();
    Feed::new(first, through).follow(Pictures { screen, ended: false })
}

struct Pictures {
    screen: Screen,
    ended: bool,
}

impl rrpc::FeedSource<ScreenChange> for Pictures {
    async fn next(&mut self) -> rrpc::Result<Change<ScreenChange>> {
        if self.ended {
            return std::future::pending().await;
        }
        let value = if let Some(picture) = self.screen.next().await.map_err(|_| Error::Internal)? {
            ScreenChange::Picture(picture)
        } else {
            self.ended = true;
            ScreenChange::Ended
        };
        Ok(Change::Value { value, through: self.screen.sent() })
    }
}

impl Terminals for Serves {
    async fn running(&self, _: Context) -> rrpc::Result<Feed<Vec<RunningTerminal>, TerminalChange>> {
        let held = self.worker.state.lock().listing_terminals.take();
        if let Some((notify, release)) = held {
            let _ = notify.send(());
            let _ = release.await;
        }
        Ok(self.worker.state.lock().terminals.running())
    }

    fn screen(
        &self,
        _: Context,
        terminal: TerminalId,
    ) -> impl Future<Output = rrpc::Result<Admission<ScreenFeed, ApiError>>> {
        let shown = self.worker.state.lock().terminals.terminal(&terminal).and_then(|terminal| terminal.screen());
        std::future::ready(Ok(match shown {
            Ok((first, screen)) => Admission::Accepted(follow(first, screen)),
            Err(error) => Admission::Refused(error),
        }))
    }

    async fn start(&self, cx: Context, request: TerminalStart) -> HandlerResult<Result<(), ApiError>> {
        let answer = self.worker.answer(request, |worker, start| {
            let shows = TerminalShows { size: start.size, bytes: Vec::new() };
            worker.terminals.seed(start.terminal, start.opened_at_ms, &shows);
            Ok(())
        });
        cx.reply(answer.await)
    }

    async fn typed(&self, cx: Context, request: TerminalTyped) -> HandlerResult<Result<(), ApiError>> {
        cx.reply(self.worker.answer(request, |_, _| Ok(())).await)
    }

    async fn fit(&self, cx: Context, request: TerminalFit) -> HandlerResult<Result<TerminalFitReply, ApiError>> {
        let answer = self.worker.answer(request, |worker, fit| worker.terminals.terminal(&fit.terminal)?.fit(&fit));
        cx.reply(answer.await)
    }

    async fn stop(&self, cx: Context, request: TerminalStop) -> HandlerResult<Result<(), ApiError>> {
        let answer = self.worker.answer(request, |worker, stop| {
            worker.terminals.end(&stop.terminal, TerminalExit { code: None });
            Ok(())
        });
        cx.reply(answer.await)
    }

    async fn rows(&self, cx: Context, request: TerminalRows) -> HandlerResult<Result<TerminalRowsReply, ApiError>> {
        let answer = self.worker.answer(request, |worker, rows| worker.terminals.terminal(&rows.terminal)?.rows(&rows));
        cx.reply(answer.await)
    }

    async fn bounds(
        &self,
        cx: Context,
        request: TerminalBounds,
    ) -> HandlerResult<Result<TerminalBoundsReply, ApiError>> {
        let answer =
            self.worker.answer(request, |worker, asked| worker.terminals.terminal(&asked.terminal)?.bounds(&asked));
        cx.reply(answer.await)
    }

    async fn text(
        &self,
        cx: Context,
        request: TerminalText,
    ) -> HandlerResult<Result<Option<TerminalTextReply>, ApiError>> {
        let answer = self
            .worker
            .answer(request, |worker, asked| worker.terminals.terminal(&asked.terminal)?.text(&asked).map(Some));
        cx.reply(answer.await)
    }
}
