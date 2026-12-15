//! Provider choices and the records that use them share the store's writer. No provider is
//! contacted in a transaction. A changed default affects the next choice, never an existing one.
use protocol::client::machines::{ChangeProvider, ProviderChange};
use protocol::model::{MachineSettings, Project, ProjectId, ProviderName, ProviderSettings, Rev};
use rusqlite::{Connection, OptionalExtension as _, params};

use super::repos::{ProjectColumns, project_from_row};
use super::{ByColumn, Columns, OneValue, Store, StoreError, columns, json_from, lock, required_json_at};
use crate::provider_set::{Entry, ProviderConfiguration};

columns! { struct Configuration { default_id, workers } }
columns! { struct ConnectionColumns { id, launch, settings } }
columns! { struct ProjectChoice { project_id, settings } }

pub(crate) struct SavedProvider {
    pub rev: Rev,
    pub projects: Vec<Project>,
}

fn json(value: &impl serde::Serialize) -> rusqlite::Result<String> {
    serde_json::to_string(value).map_err(|e| rusqlite::Error::ToSqlConversionFailure(e.into()))
}

impl Store {
    /// Stand-in providers have no launch command to import.
    pub(crate) fn register_providers(&self, ids: &[&str]) -> Result<(), StoreError> {
        self.lasting(|tx| {
            for id in ids {
                tx.execute("INSERT OR IGNORE INTO machine_providers(id) VALUES(?)", [id])?;
            }
            if let Some(default) = ids.first() {
                tx.execute("INSERT OR IGNORE INTO provider_configuration VALUES(1,?,'[]')", [default])?;
            }
            Ok(())
        })
    }

    pub(crate) fn provider_configuration(&self) -> Result<Option<ProviderConfiguration>, StoreError> {
        let db = lock(&self.reader);
        let sql = format!("SELECT {} FROM provider_configuration", Configuration::LIST);
        let c = Configuration::at(0);
        let saved = db
            .query_row(&sql, [], |row| {
                Ok(ProviderConfiguration {
                    default: Some(row.at::<String>(c.default_id)?.into()),
                    workers: required_json_at(row, c.workers)?,
                    ..ProviderConfiguration::default()
                })
            })
            .optional()?;
        let Some(mut result) = saved else { return Ok(None) };
        let sql = format!("SELECT {} FROM machine_providers ORDER BY rowid", ConnectionColumns::LIST);
        let c = ConnectionColumns::at(0);
        let mut statement = db.prepare(&sql)?;
        let mut rows = statement.query([])?;
        while let Some(row) = rows.next()? {
            let id = ProviderName::from(row.at::<String>(c.id)?);
            result.settings.insert(id, required_json_at(row, c.settings)?);
            if let Some(launch) = row.at::<Option<String>>(c.launch)? {
                result.providers.push(json_from(c.launch, &launch)?);
            }
        }
        Ok(Some(result))
    }

    /// The singleton row is also the import marker. Even an empty configuration wins over
    /// a file left on disk, so removing the last provider cannot resurrect it on restart.
    pub(crate) fn import_providers(&self, config: &ProviderConfiguration) -> Result<(), StoreError> {
        self.lasting(|tx| {
            let default = config.default.as_ref().map_or(ProviderName::LOCAL, ProviderName::as_str);
            tx.execute("INSERT OR IGNORE INTO machine_providers(id) VALUES (?)", [default])?;
            for entry in &config.providers {
                if !entry.name.is_local() && entry.provider.is_some() != entry.program.is_some() {
                    tx.execute(
                        "INSERT INTO machine_providers(id,launch) VALUES (?,?)
                        ON CONFLICT(id) DO UPDATE SET launch=excluded.launch WHERE launch IS NULL",
                        params![entry.name.as_str(), json(entry)?],
                    )?;
                }
            }
            for (name, profile) in &config.settings {
                tx.execute(
                    "INSERT INTO machine_providers(id,settings) VALUES (?,?)
                    ON CONFLICT(id) DO UPDATE SET settings=excluded.settings",
                    params![name.as_str(), json(profile)?],
                )?;
            }
            tx.execute("INSERT INTO provider_configuration VALUES(1,?,?)", params![default, json(&config.workers)?])?;
            Ok(())
        })
    }

    pub(crate) fn save_provider(
        &self,
        change: &ChangeProvider,
    ) -> Result<Result<SavedProvider, &'static str>, StoreError> {
        self.lasting(|tx| {
            let id = change.name.as_str();
            let mut projects = Vec::new();
            match &change.change {
                ProviderChange::MakeDefault => {
                    tx.execute("UPDATE provider_configuration SET default_id=?", [id])?;
                }
                ProviderChange::Remove => {
                    if let Some(reason) = still_used(tx, id, None)? {
                        return Ok(Err(reason));
                    }
                    projects = clear_project_choices(tx, id)?;
                    tx.execute("DELETE FROM machine_providers WHERE id=?", [id])?;
                }
                ProviderChange::Save { settings } | ProviderChange::AddMicrosandbox { settings, .. } => {
                    if let Some(reason) = still_used(tx, id, Some(settings))? {
                        return Ok(Err(reason));
                    }
                    if let ProviderChange::AddMicrosandbox { .. } = &change.change {
                        let launch = Entry::microsandbox(change.name.clone());
                        let added = tx.execute(
                            "INSERT INTO machine_providers(id,settings,launch) VALUES (?,?,?)
                            ON CONFLICT(id) DO NOTHING",
                            params![id, json(settings)?, json(&launch)?],
                        )?;
                        if added == 0 {
                            return Ok(Err("That connection already exists."));
                        }
                    } else {
                        tx.execute("UPDATE machine_providers SET settings=? WHERE id=?", params![json(settings)?, id])?;
                    }
                }
                ProviderChange::Test | ProviderChange::Unknown => return Ok(Err("Unknown provider change.")),
            }
            let rev = Rev::new(super::database::bump(tx, "rev")?);
            Ok(Ok(SavedProvider { rev, projects }))
        })
    }
}

/// Removing the connection clears its project defaults along with the scripts and sizes.
/// Advance each affected project's revision so connected clients also see the change.
fn clear_project_choices(db: &Connection, id: &str) -> rusqlite::Result<Vec<Project>> {
    let mut delete = db.prepare("DELETE FROM project_machines WHERE provider=? RETURNING project_id")?;
    let ids = delete.query_map([id], OneValue::read::<String>)?.collect::<rusqlite::Result<Vec<_>>>()?;
    let mut read = db.prepare(&format!("SELECT {} FROM projects WHERE id=?", ProjectColumns::LIST))?;
    ids.into_iter()
        .map(|project| {
            db.execute("UPDATE projects SET name=name WHERE id=?", [&project])?;
            read.query_row([&project], project_from_row)
        })
        .collect()
}

fn still_used(db: &Connection, id: &str, next: Option<&ProviderSettings>) -> rusqlite::Result<Option<&'static str>> {
    let only = next.and_then(|s| s.project.as_ref()).map(ProjectId::as_str);
    if let Some(project) = only
        && !db.query_row("SELECT EXISTS(SELECT 1 FROM projects WHERE id=?)", [project], OneValue::read::<bool>)?
    {
        return Ok(Some("Choose a project on this hub."));
    }
    if next.is_none() || only.is_some() {
        let workspaces = "SELECT EXISTS(SELECT 1 FROM workspaces WHERE provider=? AND project_id IS NOT ?)";
        if db.query_row(workspaces, params![id, only], OneValue::read::<bool>)? {
            return Ok(Some("A workspace still needs this provider, including for restore."));
        }
        let images = "SELECT EXISTS(SELECT 1 FROM instances i LEFT JOIN base_images b ON b.instance_id=i.id
            WHERE i.provider=?1 AND (?2 IS NULL OR b.project_id IS NOT NULL AND b.project_id != ?2))";
        if db.query_row(images, params![id, only], OneValue::read::<bool>)? {
            return Ok(Some("A machine or image still needs this provider."));
        }
    }
    let Some(next) = next else { return Ok(None) };
    let c = ProjectChoice::at(0);
    let sql = format!("SELECT {} FROM project_machines WHERE provider=?", ProjectChoice::LIST);
    let mut statement = db.prepare(&sql)?;
    let mut rows = statement.query([id])?;
    while let Some(row) = rows.next()? {
        let settings: MachineSettings = required_json_at(row, c.settings)?;
        let project = row.at::<String>(c.project_id)?;
        if settings.preferred && !next.available_to(&project.into()) {
            return Ok(Some("Choose another default for projects using this provider first."));
        }
        if let Some(preset) = settings.preset.as_ref()
            && !next.sizes.contains_key(preset)
        {
            return Ok(Some("A project still uses that size. Change its workspace size first."));
        }
    }
    Ok(None)
}

/// Recheck a previously chosen ID inside the transaction that records the new dependency.
/// A default or label can change while the provider is answering.
pub(super) fn accepts(db: &Connection, id: &str, project: &str, preset: Option<&str>) -> rusqlite::Result<bool> {
    let query = "SELECT settings FROM machine_providers WHERE id=?";
    let profile: Option<ProviderSettings> =
        db.query_row(query, [id], |row| required_json_at(row, OneValue)).optional()?;
    Ok(profile.is_some_and(|p| {
        p.project.as_ref().is_none_or(|only| only.as_str() == project)
            && preset.is_none_or(|label| p.sizes.contains_key(label))
    }))
}

#[cfg(test)]
mod tests {
    use protocol::client::machines::{ChangeMachine, MachineChange};

    use super::*;
    use crate::store::tests::open_in;

    #[test]
    fn a_failed_insert_leaves_the_provider_configuration_unchanged() {
        let dir = tempfile::tempdir().unwrap();
        let store = open_in(dir.path());
        store.import_providers(&ProviderConfiguration::default()).unwrap();
        let previous = store.hub_settings().unwrap();
        lock(&store.writer)
            .execute_batch(
                "CREATE TEMP TRIGGER refuse_settings BEFORE INSERT ON machine_providers
            BEGIN SELECT RAISE(ABORT, 'settings write failed'); END;",
            )
            .unwrap();
        let add = ChangeProvider {
            name: "linux".into(),
            expected: None,
            change: ProviderChange::AddMicrosandbox { settings: ProviderSettings::default() },
        };
        assert!(store.save_provider(&add).is_err());
        assert!(store.provider_configuration().unwrap().unwrap().providers.is_empty());
        assert_eq!(store.hub_settings().unwrap(), previous);
    }

    #[test]
    fn removal_clears_only_the_removed_connections_settings_across_projects() {
        let dir = tempfile::tempdir().unwrap();
        let store = open_in(dir.path());
        store.register_providers(&["local", "remote"]).unwrap();
        let remove = ChangeProvider { name: "remote".into(), expected: None, change: ProviderChange::Remove };
        let project = |id: &str| store.get_project(&id.into()).unwrap();
        let save = |id: &str, name: &str| ChangeMachine {
            project: id.into(),
            provider: name.into(),
            expected: project(id).rev,
            change: MachineChange::Save {
                settings: MachineSettings {
                    preferred: name == "remote" && id == "p",
                    setup: "make setup".into(),
                    archive: "make clean".into(),
                    image: "make install".into(),
                    size: Some(protocol::provider::Size { cpus: 4, memory_mib: 8192 }),
                    ..Default::default()
                },
            },
        };
        for id in ["p", "q"] {
            store.add_project(&id.into(), &format!("repo-{id}").into(), id, &format!("/{id}"), 0).unwrap();
            assert!(store.change_machine(&save(id, "local")).unwrap());
            assert!(store.change_machine(&save(id, "remote")).unwrap());
        }
        let before = [project("p"), project("q")];
        assert_eq!(before[0].preferred_provider(), Some(&remove.name));
        let saved = store.save_provider(&remove).unwrap().unwrap();
        assert_eq!(saved.projects.len(), 2);
        for old in before {
            let updated = project(old.id.as_str());
            assert!(saved.projects.contains(&updated));
            assert!(updated.rev > old.rev);
            assert!(updated.preferred_provider().is_none());
            assert!(!updated.machines.contains_key(&remove.name));
            let local = ProviderName::from("local");
            assert_eq!(updated.machines[&local], old.machines[&local]);
        }
        assert!(!store.change_machine(&save("p", "remote")).unwrap());
    }
}
