use protocol::client::machines::{ChangeMachine, MachineChange};
use protocol::model::{InstanceId, MachineSettings, ProjectId};
use rusqlite::{OptionalExtension as _, params};

use super::super::{OneValue, Store, StoreError, lock};

impl Store {
    pub(crate) fn machine_settings(
        &self,
        project: &ProjectId,
        provider: &protocol::model::ProviderName,
    ) -> Result<MachineSettings, StoreError> {
        let settings: Option<String> = lock(&self.reader)
            .query_row(
                "SELECT settings FROM project_machines WHERE project_id=? AND provider=?",
                params![project.as_str(), provider.as_str()],
                OneValue::read,
            )
            .optional()?;
        Ok(settings.map(|value| serde_json::from_str(&value)).transpose()?.unwrap_or_default())
    }

    /// Take a revision once, including for a manual rebuild. The build gate serializes callers on this provider.
    pub(crate) fn change_machine(&self, change: &ChangeMachine) -> Result<bool, StoreError> {
        let project = change.project.as_str();
        let provider = change.provider.as_str();
        self.transaction(|tx| {
            let valid = "SELECT EXISTS(SELECT 1 FROM projects WHERE id=? AND rev=?)";
            let matches: bool = tx.query_row(valid, params![project, change.expected.get()], OneValue::read)?;
            let preset = if let MachineChange::Save {settings} = &change.change {settings.preset.as_deref()} else {None};
            if !matches || !super::super::providers::accepts(tx,provider,project,preset)? {
                return Ok(false);
            }
            match &change.change {
                MachineChange::DeleteImage { image } => {
                    // A workspace ID can name a live machine. Only accept an image owned by this project and provider.
                    let mark = "UPDATE instances SET stage='destroying'
                        WHERE id=? AND provider=? AND stage IN ('ready','destroying')
                        AND EXISTS(SELECT 1 FROM base_images b WHERE b.instance_id=instances.id
                            AND b.project_id=? AND b.built_at_ms IS NOT NULL)";
                    if tx.execute(mark, params![image.as_str(), provider, project])? != 1 {
                        return Ok(false);
                    }
                }
                MachineChange::RollBack { image } => {
                    let kept = "SELECT EXISTS(SELECT 1 FROM base_images b JOIN instances i ON b.instance_id=i.id
                        WHERE b.instance_id=? AND b.project_id=? AND i.provider=?
                            AND i.stage='ready' AND b.built_at_ms IS NOT NULL)";
                    let ready: bool = tx.query_row(kept, params![image.as_str(), project, provider], OneValue::read)?;
                    if !ready {
                        return Ok(false);
                    }
                    let choose = "UPDATE base_images SET selected=(instance_id=?) WHERE project_id=?
                        AND instance_id IN (SELECT id FROM instances WHERE provider=?)";
                    tx.execute(choose, params![image.as_str(), project, provider])?;
                }
                MachineChange::Prefer { enabled } => {
                    tx.execute("UPDATE project_machines SET settings=json_remove(settings,'$.preferred')
                        WHERE project_id=? AND json_extract(settings,'$.preferred')=1",[project])?;
                    if *enabled {
                        tx.execute("INSERT INTO project_machines(project_id,provider,settings) VALUES (?,?,json_object('preferred',json('true')))
                            ON CONFLICT(project_id,provider) DO UPDATE SET settings=json_set(settings,'$.preferred',json('true'))",params![project,provider])?;
                    }
                }
                MachineChange::Save { settings } => {
                    let save = "INSERT INTO project_machines(project_id,provider,settings) VALUES (?,?,?)
                        ON CONFLICT(project_id,provider) DO UPDATE SET settings=excluded.settings";
                    let json = serde_json::to_string(settings)
                        .map_err(|e| rusqlite::Error::ToSqlConversionFailure(e.into()))?;
                    tx.execute(save, params![project, provider, json])?;
                }
                MachineChange::Rebuild => {}
                MachineChange::Unknown => return Ok(false),
            }
            tx.execute("UPDATE projects SET name=name WHERE id=?", [project])?;
            Ok(true)
        })
    }

    pub(crate) fn record_image_output(&self, id: &InstanceId, output: &str) -> Result<(), StoreError> {
        lock(&self.writer).execute(
            "UPDATE image_builds SET output=?1 WHERE id=?2 AND output!=?1 AND ended IS NULL",
            params![output, id.as_str()],
        )?;
        Ok(())
    }

    pub(crate) fn fail_image(&self, id: &InstanceId, error: &str) -> Result<(), StoreError> {
        lock(&self.writer).execute(
            "UPDATE image_builds SET ended=?,error=? WHERE id=?",
            params![self.clock.now_ms(), error, id.as_str()],
        )?;
        Ok(())
    }

    pub(crate) fn image_log(&self, project: &ProjectId, image: &InstanceId) -> Result<String, StoreError> {
        lock(&self.reader)
            .query_row(
                "SELECT output || CASE WHEN error IS NULL THEN '' ELSE char(10) || error END
            FROM image_builds WHERE project_id=? AND id=?",
                params![project.as_str(), image.as_str()],
                OneValue::read,
            )
            .optional()?
            .ok_or_else(|| StoreError::NotFound { kind: "image build", id: image.to_string() })
    }
}
