use std::time::Instant;

use protocol::capability::settings::Effort;
use protocol::client::{ApiError, ErrorCode};
use protocol::levels::{Level, LevelId, ModelChoice, ModelPreferences, ModelSpeed};
use protocol::model::{AgentKind, ModelName, Rev};
use rusqlite::{Connection, OptionalExtension as _, params};
use serde::{Deserialize, Serialize};

use super::super::{ByColumn, Columns, Store, StoreError, columns, database, lock, rev_of};

/// Following Roundhouse stores no copy. An edited scale keeps its selectors and order across upgrades.
#[derive(Serialize, Deserialize)]
struct Saved {
    custom: Option<Vec<Level>>,
    start: LevelId,
    speeds: Vec<ModelSpeed>,
}

fn recommended() -> Vec<Level> {
    use Effort::{High, Medium, Xhigh};
    let choice = |agent, id, effort| ModelChoice { agent, model: ModelName::named(id), effort };
    let sol = |effort| choice(AgentKind::Codex, "gpt-6.2-sol", effort);
    let astra = |effort| choice(AgentKind::Codex, "gpt-6.3-astra", effort);
    let opus = |effort| choice(AgentKind::Claude, "opus", effort);
    let fable = |effort| choice(AgentKind::Claude, "fable", effort);
    let sonnet = |effort| choice(AgentKind::Claude, "sonnet", effort);
    let helium = |effort| choice(AgentKind::Antigravity, "gemini-helium", effort);
    let neon = |effort| choice(AgentKind::Antigravity, "gemini-4-neon", effort);
    vec![
        Level { id: LevelId(1), choices: vec![sol(Medium), helium(Medium), sonnet(High)] },
        Level { id: LevelId(2), choices: vec![sol(Xhigh), opus(Medium), neon(Medium)] },
        Level { id: LevelId(3), choices: vec![astra(Medium), opus(High), helium(Xhigh)] },
        Level { id: LevelId(4), choices: vec![astra(High), fable(Medium), neon(High), opus(Xhigh)] },
        Level { id: LevelId(5), choices: vec![astra(Xhigh), neon(Xhigh), fable(High)] },
    ]
}

impl Saved {
    fn effective(self, rev: Rev) -> ModelPreferences {
        let custom = self.custom.is_some();
        let levels = self.custom.unwrap_or_else(recommended);
        ModelPreferences { rev, levels, custom, start: self.start, speeds: self.speeds }
    }
}

pub(in crate::store) fn preferences(conn: &Connection) -> Result<ModelPreferences, StoreError> {
    columns! { struct Prefs { settings, rev } }
    let c = Prefs::at(0);
    let query = format!("SELECT {} FROM model_preferences WHERE id=1", Prefs::LIST);
    let row = conn.query_row(&query, [], |row| Ok((row.at::<String>(c.settings)?, rev_of(row, c.rev)?))).optional()?;
    Ok(match row {
        Some((text, rev)) => serde_json::from_str::<Saved>(&text)?.effective(rev),
        None => Saved { custom: None, start: LevelId(4), speeds: Vec::new() }.effective(Rev::default()),
    })
}

impl Store {
    pub(crate) fn model_preferences(&self) -> Result<ModelPreferences, StoreError> {
        preferences(&lock(&self.reader))
    }

    pub(crate) fn save_model_preferences(
        &self,
        requested: ModelPreferences,
        deadline: Option<Instant>,
        authorize: impl FnOnce() -> Result<(), ApiError>,
    ) -> Result<Option<ModelPreferences>, ApiError> {
        let Some(mut writer) = self.writer_until(deadline) else { return Ok(None) };
        let tx = writer.transaction().map_err(StoreError::from)?;
        authorize()?;
        let current = preferences(&tx)?;
        if current.rev != requested.rev {
            return Err(ApiError::new(ErrorCode::Conflict, "Model preferences changed on another device."));
        }
        let saved = Saved {
            custom: requested.custom.then_some(requested.levels),
            start: requested.start,
            speeds: requested.speeds,
        };
        let text = serde_json::to_string(&saved).map_err(StoreError::from)?;
        let mut next = saved.effective(current.rev);
        if !next.valid() {
            return Err(ApiError::new(ErrorCode::InvalidRequest, "Check the levels, starting level and model speeds."));
        }
        if current != next {
            next.rev = Rev::new(database::bump(&tx, "rev").map_err(StoreError::from)?);
            tx.execute(
                "INSERT INTO model_preferences(id,settings,rev) VALUES (1,?1,?2)
                 ON CONFLICT(id) DO UPDATE SET settings=excluded.settings,rev=excluded.rev",
                params![text, next.rev.get().cast_signed()],
            )
            .map_err(StoreError::from)?;
            tx.commit().map_err(StoreError::from)?;
        }
        Ok(Some(next))
    }
}
