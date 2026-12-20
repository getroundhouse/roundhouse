use std::sync::Arc;

use protocol::client::tool_server_checks::ToolServerToCheck;
use protocol::client::tool_server_saves::{SaveWhen, ToolServerSave, ToolServerSaved};
use protocol::client::{ApiError, ErrorCode};
use protocol::model::ToolServerSaveId;
use tokio::sync::watch;

use super::super::{Hub, off_thread};
use super::saves::Save;
use crate::tool_servers::{Kept, Saving, When};

impl Hub {
    /// Begun as its connection reads it, so a cancel the connection sends after it finds it. Let go of once `closed`
    /// says the connection has closed, before the hub begins to save it, since nobody is left to say it was saved.
    pub(crate) fn tool_server_save(
        self: &Arc<Self>,
        asked: ToolServerSave,
        closed: watch::Receiver<bool>,
    ) -> Result<impl Future<Output = Result<ToolServerSaved, ApiError>> + Send + 'static, ApiError> {
        let ToolServerSave { id, of, when } = asked;
        if matches!(of, ToolServerToCheck::Add(_)) {
            return Err(crate::tool_servers::needs_project());
        }
        let save = self.tool_sign_ins.saves.begin(&id)?;
        let under_way = UnderWay { hub: Arc::clone(self), id, save };
        Ok(async move { Arc::clone(&under_way.hub).save_tool_server(of, when, under_way, closed).await })
    }

    pub(crate) fn tool_server_save_cancel(&self, id: &ToolServerSaveId) {
        self.tool_sign_ins.saves.cancel(id);
    }

    /// Nothing is held while the server is asked, which ends as soon as the save is let go of, so its place among those
    /// asked is free at once.
    async fn save_tool_server(
        &self,
        of: ToolServerToCheck,
        when: SaveWhen,
        under_way: UnderWay,
        mut closed: watch::Receiver<bool>,
    ) -> Result<ToolServerSaved, ApiError> {
        let when = match when {
            SaveWhen::Listed => When::Listed,
            SaveWhen::Anyway => When::Anyway,
            SaveWhen::Unknown => {
                return Err(ApiError::new(ErrorCode::InvalidRequest, "this hub doesn't know when that's to be saved"));
            }
        };
        let of = Arc::new(of);
        let (servers, saving, still) =
            (Arc::clone(&self.tool_servers), Arc::clone(&of), still_wanted(&under_way.save, &closed));
        let to_ask = match off_thread(move || servers.save_or_ask(&saving, when, still)).await? {
            Saving::Done(kept) => return Ok(self.saved(kept, under_way)),
            Saving::Ask(to_ask) => to_ask,
        };
        let listed = {
            let _asking = self.tool_sign_ins.checks.begin()?;
            tokio::select! {
                listed = self.ask_for_tools(&to_ask) => listed,
                () = under_way.save.cancelled() => return Ok(ToolServerSaved::Cancelled),
                _ = closed.wait_for(|closed| *closed) => return Ok(ToolServerSaved::Cancelled),
            }
        };
        if let Err(why) = listed {
            return Ok(ToolServerSaved::NotListed { why });
        }
        let (servers, still) = (Arc::clone(&self.tool_servers), still_wanted(&under_way.save, &closed));
        let kept = off_thread(move || servers.save_asked(&of, &to_ask, still)).await?;
        Ok(self.saved(kept, under_way))
    }

    fn saved(&self, kept: Kept, under_way: UnderWay) -> ToolServerSaved {
        drop(under_way);
        match kept {
            Kept::Saved(change) => ToolServerSaved::Saved { server: self.announce_tool_server(change) },
            Kept::LetGo => ToolServerSaved::Cancelled,
        }
    }
}

struct UnderWay {
    hub: Arc<Hub>,
    id: ToolServerSaveId,
    save: Arc<Save>,
}

impl Drop for UnderWay {
    fn drop(&mut self) {
        self.hub.tool_sign_ins.saves.end(&self.id, &self.save);
    }
}

fn still_wanted(save: &Arc<Save>, closed: &watch::Receiver<bool>) -> impl FnOnce() -> bool + Send + 'static {
    let (save, closed) = (Arc::clone(save), closed.clone());
    move || !*closed.borrow() && closed.has_changed().is_ok() && save.keep()
}
