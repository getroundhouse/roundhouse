use protocol::client::machines::{ChangeMachine, MachineChange};
use protocol::model::{InstanceId, MachineSettings, ProjectId, ProviderName};
use rusqlite::{Connection, OptionalExtension as _, params};

use super::super::{OneValue, Store, StoreError, lock};

impl Store {
    pub(crate) fn machine_settings(
        &self,
        project: &ProjectId,
        provider: &ProviderName,
    ) -> Result<MachineSettings, StoreError> {
        settings_of(&lock(&self.reader), project, provider)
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
                    save(tx, project, provider, settings)?;
                }
                MachineChange::Rebuild => {}
                MachineChange::Unknown => return Ok(false),
            }
            tx.execute("UPDATE projects SET name=name WHERE id=?", [project])?;
            Ok(true)
        })
    }

    /// `false` if the script isn't `before` any more. Leaves the provider's other settings as they are.
    pub(crate) fn save_image_script(
        &self,
        project: &ProjectId,
        provider: &ProviderName,
        (before, after): (&str, &str),
    ) -> Result<bool, StoreError> {
        self.transaction(|tx| {
            let mut settings = settings_of(tx, project, provider)?;
            if settings.image != before
                || !super::super::providers::accepts(
                    tx,
                    provider.as_str(),
                    project.as_str(),
                    settings.preset.as_deref(),
                )?
            {
                return Ok(false);
            }
            settings.image = after.into();
            save(tx, project.as_str(), provider.as_str(), &settings)?;
            tx.execute("UPDATE projects SET name=name WHERE id=?", [project.as_str()])?;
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

fn settings_of(db: &Connection, project: &ProjectId, provider: &ProviderName) -> Result<MachineSettings, StoreError> {
    let read = "SELECT settings FROM project_machines WHERE project_id=? AND provider=?";
    let settings: Option<String> =
        db.query_row(read, params![project.as_str(), provider.as_str()], OneValue::read).optional()?;
    Ok(settings.map(|value| serde_json::from_str(&value)).transpose()?.unwrap_or_default())
}

fn save(tx: &Connection, project: &str, provider: &str, settings: &MachineSettings) -> Result<(), StoreError> {
    let save = "INSERT INTO project_machines(project_id,provider,settings) VALUES (?,?,?)
        ON CONFLICT(project_id,provider) DO UPDATE SET settings=excluded.settings";
    tx.execute(save, params![project, provider, serde_json::to_string(settings)?])?;
    Ok(())
}
