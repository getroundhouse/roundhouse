use protocol::client::ApiError;
use protocol::model::Session;
use tracing::warn;

use super::LiveSession;
use crate::attachment_files::FileFor;

impl LiveSession {
    pub(crate) async fn close(&self) -> Result<Session, ApiError> {
        let hub = self.hub()?;
        let closed_at = hub.now_ms();
        let id = self.id.clone();
        let told = {
            // An agent being started right now either finishes first, and is stopped below, or sees this.
            let starts = self.configuring.lock().await;
            let (let_go_of, told) = hub.committing(move |store| store.set_session_closed(&id, Some(closed_at))).await?;
            self.announce_questions(&hub).await;
            self.state.lock().closed_at_ms = Some(closed_at);
            // Closing it ended its waits, whose records keep what they last read from now, and which may have been
            // keeping the machine awake.
            hub.wait_reads_settled().await;
            hub.work_changed();
            hub.let_go_of_bytes(&FileFor::Session(self.id.clone()), &let_go_of).await;
            // Closing it ended its waits. It's closed whether or not they come off its list.
            if let Err(e) = self.unlist_waits_holding(&starts).await {
                warn!(
                    name: "session.waits_not_cleared",
                    session_id = %self.id,
                    error = %e,
                    "Couldn't take a closed chat's waits off its list"
                );
            }
            told
        };
        // Past anything in the queue, so a prompt waiting on setup can't outlive this. It's closed whether
        // or not the agent stopped cleanly, so everyone hears that first.
        let stopped = self.stop_after_close(&hub).await;
        let announced = self.announce(&hub).await;
        hub.after_judging(told).await;
        stopped?;
        announced
    }

    pub(crate) async fn reopen(&self) -> Result<Session, ApiError> {
        let hub = self.hub()?;
        let id = self.id.clone();
        hub.committing(move |store| store.set_session_closed(&id, None)).await?;
        self.state.lock().closed_at_ms = None;
        self.announce(&hub).await
    }
}
