use std::future::ready;

use protocol::client::ApiError;
use protocol::model::TerminalId;
use protocol::terminal::{
    TerminalBoundsReply, TerminalFitReply, TerminalPicture, TerminalRowsReply, TerminalTextReply,
};
use protocol::worker::terminals::{
    RunningTerminal, ScreenChange, TerminalBounds, TerminalChange, TerminalFit, TerminalRows, TerminalStart,
    TerminalStop, TerminalText, TerminalTyped, Terminals,
};
use rrpc::{Admission, Context, Feed, HandlerResult};

use super::service::Service;

impl Terminals for Service {
    fn running(&self, _cx: Context) -> impl Future<Output = rrpc::Result<Feed<Vec<RunningTerminal>, TerminalChange>>> {
        ready(Ok(self.state.terminals.list()))
    }

    async fn screen(
        &self,
        _cx: Context,
        terminal: TerminalId,
    ) -> rrpc::Result<Admission<Feed<TerminalPicture, ScreenChange>, ApiError>> {
        Ok(match self.state.terminals.screen(&terminal) {
            Ok(screen) => screen.feed(&terminal).await,
            Err(error) => Admission::Refused(error),
        })
    }

    async fn start(&self, cx: Context, request: TerminalStart) -> HandlerResult<Result<(), ApiError>> {
        let given = self.state.git_environment.current();
        cx.reply(self.state.terminals.start(request, given).await)
    }

    fn typed(&self, cx: Context, request: TerminalTyped) -> impl Future<Output = HandlerResult<Result<(), ApiError>>> {
        ready(cx.reply(self.state.terminals.typed(request)))
    }

    async fn fit(&self, cx: Context, request: TerminalFit) -> HandlerResult<Result<TerminalFitReply, ApiError>> {
        let fitted = match self.state.terminals.fit(request) {
            Ok(fitted) => fitted.await,
            Err(error) => Err(error),
        };
        cx.reply(fitted)
    }

    fn stop(&self, cx: Context, request: TerminalStop) -> impl Future<Output = HandlerResult<Result<(), ApiError>>> {
        self.state.terminals.stop(&request.terminal);
        ready(cx.reply(Ok(())))
    }

    async fn rows(&self, cx: Context, request: TerminalRows) -> HandlerResult<Result<TerminalRowsReply, ApiError>> {
        cx.reply(self.state.terminals.rows(request).await)
    }

    async fn bounds(
        &self,
        cx: Context,
        request: TerminalBounds,
    ) -> HandlerResult<Result<TerminalBoundsReply, ApiError>> {
        cx.reply(self.state.terminals.bounds(request).await)
    }

    async fn text(
        &self,
        cx: Context,
        request: TerminalText,
    ) -> HandlerResult<Result<Option<TerminalTextReply>, ApiError>> {
        cx.reply(self.state.terminals.text(request).await)
    }
}
