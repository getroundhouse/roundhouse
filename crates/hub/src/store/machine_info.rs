use std::collections::HashMap;

use protocol::client::machines::{ChooseLocalCli, MachineLogin};
use protocol::model::{AgentAccount, AgentKind, CliSource, ProviderName, SessionId};
use rusqlite::{OptionalExtension as _, params};

use super::{ByColumn, Columns, OneValue, Store, StoreError, columns, lock};

columns! {struct Login {provider, instance, agent, machine, identity, read_at_ms}}

impl Store {
    pub(crate) fn cli_source(&self, agent: AgentKind) -> Result<CliSource, StoreError> {
        let sql = "SELECT EXISTS(SELECT 1 FROM system_clis WHERE agent=?)";
        let system = lock(&self.reader).query_row(sql, [agent.as_str()], OneValue::read::<bool>)?;
        Ok(if system { CliSource::System } else { CliSource::Managed })
    }

    pub(crate) fn choose_local_cli(tx: &rusqlite::Transaction<'_>, request: ChooseLocalCli) -> Result<(), StoreError> {
        let sql = if request.source == CliSource::System {
            "INSERT OR IGNORE INTO system_clis(agent) VALUES (?)"
        } else {
            "DELETE FROM system_clis WHERE agent=?"
        };
        tx.execute(sql, [request.agent.as_str()])?;
        Ok(())
    }

    pub(crate) fn machine_logins(&self) -> Result<Vec<MachineLogin>, StoreError> {
        let db = lock(&self.reader);
        let mut statement = db.prepare(&format!(
            "SELECT {} FROM machine_agent_logins
             WHERE json_extract(identity,'$.logged_in')=1 ORDER BY read_at_ms DESC, provider, instance",
            Login::LIST
        ))?;
        let c = Login::at(0);
        let mut rows = statement.query([])?;
        let mut logins = Vec::new();
        while let Some(row) = rows.next()? {
            let Some(agent) = AgentKind::parse(&row.at::<String>(c.agent)?) else { continue };
            logins.push(MachineLogin {
                provider: row.at::<String>(c.provider)?.into(),
                instance: row.at::<String>(c.instance)?.into(),
                agent,
                machine: row.at(c.machine)?,
                identity: serde_json::from_str(&row.at::<String>(c.identity)?)?,
                read_at_ms: row.at(c.read_at_ms)?,
            });
        }
        Ok(logins)
    }

    pub(crate) fn ambient_logins(&self) -> Result<AmbientLogins, StoreError> {
        ambient_logins(&lock(&self.reader))
    }

    /// Records the ambient login reported by a shared-machine preflight (such as Local), without a session.
    /// Shares the `(provider, instance, agent)` key with local session launches so the newer reading wins.
    pub(crate) fn remember_provider_login(
        &self,
        provider: &ProviderName,
        agent: AgentKind,
        identity: &AgentAccount,
        at: i64,
    ) -> Result<(), StoreError> {
        let json = serde_json::to_string(identity)?;
        self.transaction(|tx| {
            tx.execute(
                "INSERT INTO machine_agent_logins(provider,instance,agent,machine,identity,read_at_ms)
                 SELECT id, id, ?1, id, ?2, ?3 FROM machine_providers WHERE id=?4
                 ON CONFLICT(provider,instance,agent) DO UPDATE SET identity=excluded.identity,
                     read_at_ms=excluded.read_at_ms
                 WHERE excluded.read_at_ms >= machine_agent_logins.read_at_ms",
                params![agent.as_str(), json, at, provider.as_str()],
            )?;
            Ok(())
        })
    }
}

columns! {
    struct Ambient {
        provider,
        agent,
        logged_in = "COALESCE(json_extract(identity,'$.logged_in'), 0)",
        plan = "json_extract(identity,'$.plan')",
    }
}
columns! {struct Reported {agent, provider}}

pub(crate) struct AmbientLogin {
    pub(crate) logged_in: bool,
    pub(crate) plan: Option<String>,
}

pub(crate) type AmbientLogins = HashMap<(ProviderName, AgentKind), AmbientLogin>;

/// Newest observed ambient login per `(provider, agent)` across `machine_agent_logins`, including signed-out readings
/// (`logged_in = 0`) so cold restarts know which agents were already checked.
pub(super) fn ambient_logins(conn: &rusqlite::Connection) -> Result<AmbientLogins, StoreError> {
    let mut statement = conn.prepare_cached(&format!(
        "SELECT {} FROM machine_agent_logins ORDER BY read_at_ms DESC, provider, instance",
        Ambient::LIST,
    ))?;
    let c = Ambient::at(0);
    let mut rows = statement.query([])?;
    let mut logins = HashMap::new();
    while let Some(row) = rows.next()? {
        let provider: String = row.at(c.provider)?;
        let Some(agent) = AgentKind::parse(&row.at::<String>(c.agent)?) else { continue };
        let login = AmbientLogin { logged_in: row.at(c.logged_in)?, plan: row.at(c.plan)? };
        logins.entry((ProviderName::from(provider), agent)).or_insert(login);
    }
    Ok(logins)
}

/// Local workspaces share one login. A hub account never supplants what the machine last reported.
/// Returns `Some((agent, provider))` when a row was inserted or updated.
pub(super) fn remember_login(
    db: &rusqlite::Connection,
    session: &SessionId,
    identity: &AgentAccount,
    at: i64,
) -> rusqlite::Result<Option<(AgentKind, ProviderName)>> {
    let json = serde_json::to_string(identity).map_err(|e| rusqlite::Error::ToSqlConversionFailure(e.into()))?;
    let c = Reported::at(0);
    let row: Option<(String, String)> = db
        .query_row(
            "INSERT INTO machine_agent_logins(provider,instance,agent,machine,identity,read_at_ms)
             SELECT w.provider, CASE WHEN w.provider='local' THEN 'local' ELSE w.instance_id END,
                    x.agent, w.name, ?1, ?2
             FROM chats s JOIN chat_execution x ON x.chat_id=s.id
             JOIN workspaces w ON s.workspace_id=w.id
             WHERE s.id=?3 AND x.account_source IS NOT 'hub'
             ON CONFLICT(provider,instance,agent) DO UPDATE SET machine=excluded.machine,
                 identity=excluded.identity, read_at_ms=excluded.read_at_ms
             WHERE excluded.read_at_ms >= machine_agent_logins.read_at_ms
             RETURNING agent, provider",
            params![json, at, session.as_str()],
            |row| Ok((row.at(c.agent)?, row.at(c.provider)?)),
        )
        .optional()?;
    Ok(row.and_then(|(agent, provider)| Some((AgentKind::parse(&agent)?, ProviderName::from(provider)))))
}
