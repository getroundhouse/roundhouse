use protocol::client::machines::{ChooseLocalCli, MachineLogin};
use protocol::model::{AgentAccount, AgentKind, CliSource, SessionId};
use rusqlite::params;

use super::{ByColumn, Columns, OneValue, Store, StoreError, columns, lock};

columns! {struct Login {provider, instance, agent, machine, identity, read_at_ms}}

impl Store {
    pub(crate) fn cli_source(&self, agent: AgentKind) -> Result<CliSource, StoreError> {
        let sql = "SELECT EXISTS(SELECT 1 FROM system_clis WHERE agent=?)";
        let system = lock(&self.reader).query_row(sql, [agent.as_str()], OneValue::read::<bool>)?;
        Ok(if system { CliSource::System } else { CliSource::Managed })
    }

    pub(crate) fn choose_local_cli(&self, request: ChooseLocalCli) -> Result<(), StoreError> {
        let sql = if request.source == CliSource::System {
            "INSERT OR IGNORE INTO system_clis(agent) VALUES (?)"
        } else {
            "DELETE FROM system_clis WHERE agent=?"
        };
        self.lasting(|tx| tx.execute(sql, [request.agent.as_str()]).map(|_| ()))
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
}

/// Local workspaces share one login. A hub account never supplants what the machine last reported.
pub(super) fn remember_login(
    db: &rusqlite::Connection,
    session: &SessionId,
    identity: &AgentAccount,
    at: i64,
) -> rusqlite::Result<()> {
    let json = serde_json::to_string(identity).map_err(|e| rusqlite::Error::ToSqlConversionFailure(e.into()))?;
    db.execute(
        "INSERT INTO machine_agent_logins(provider,instance,agent,machine,identity,read_at_ms)
         SELECT w.provider, CASE WHEN w.provider='local' THEN 'local' ELSE w.instance_id END,
                x.agent, w.name, ?1, ?2
         FROM chats s JOIN chat_execution x ON x.chat_id=s.id
         JOIN workspaces w ON s.workspace_id=w.id
         WHERE s.id=?3 AND x.account_source IS NOT 'hub'
         ON CONFLICT(provider,instance,agent) DO UPDATE SET machine=excluded.machine,
             identity=excluded.identity, read_at_ms=excluded.read_at_ms
         WHERE excluded.read_at_ms >= machine_agent_logins.read_at_ms",
        params![json, at, session.as_str()],
    )?;
    Ok(())
}
