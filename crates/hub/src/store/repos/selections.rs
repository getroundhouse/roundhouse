use std::time::Instant;

use protocol::client::repositories::{Member, Selection, Selections};
use rusqlite::types::ValueRef;

use super::rows::origin;
use crate::store::{ByColumn, Columns, Store, StoreError, columns, current_rev};

columns! {
    struct Fields {
        project = "p.id", title = "p.name", repository = "r.id", name = "r.name", path = "r.path", url = "r.url"
    }
}

impl Store {
    pub(crate) fn repository_selections(&self, deadline: Instant, bytes: usize) -> Result<Selections, StoreError> {
        let mut reader = self.reader.try_lock_until(deadline).ok_or(StoreError::SelectionLimit)?;
        // A blocking task can start after the caller has stopped waiting.
        if Instant::now() >= deadline {
            return Err(StoreError::SelectionLimit);
        }
        let tx = reader.transaction()?;
        let through = current_rev(&tx)?;
        let mut projects = selections(&tx, deadline, bytes)?;
        tx.commit()?;
        drop(reader);
        projects.sort_unstable_by(|a, b| (&a.name, &a.id).cmp(&(&b.name, &b.id)));
        Ok(Selections { through, projects })
    }
}

/// Scan projects by rowid so SQLite can read each project's members in index order.
/// The left join makes a missing active member fail the read instead of hiding a project.
fn selections(
    tx: &rusqlite::Transaction<'_>,
    deadline: Instant,
    mut left: usize,
) -> Result<Vec<Selection>, StoreError> {
    let mut statement = tx.prepare_cached(&format!(
        "SELECT {} FROM projects p LEFT JOIN repositories r ON r.project_id = p.id AND r.detached = 0
         WHERE p.archived IS NULL ORDER BY p.rowid, r.position",
        Fields::LIST
    ))?;
    let c = Fields::at(0);
    let mut projects: Vec<Selection> = Vec::new();
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        if Instant::now() >= deadline {
            return Err(StoreError::SelectionLimit);
        }
        let id = row.borrowed_at(c.project)?.as_str().map_err(rusqlite::Error::from)?;
        let previous = projects.last_mut().filter(|p| p.id.as_str() == id);
        // Bound the projection before copying text. The runtime separately checks the encoded snapshot.
        let bytes = |column| -> rusqlite::Result<usize> {
            Ok(if let ValueRef::Text(value) = row.borrowed_at(column)? { value.len() } else { 0 })
        };
        let base =
            if previous.is_some() { size_of::<Member>() } else { size_of::<Selection>() + id.len() + bytes(c.title)? };
        let size = base + bytes(c.repository)? + bytes(c.name)? + bytes(c.path)? + bytes(c.url)?;
        left = left.checked_sub(size).ok_or(StoreError::SelectionLimit)?;
        let member = Member {
            id: row.at::<String>(c.repository)?.into(),
            name: row.at(c.name)?,
            origin: origin(row, c.path, c.url)?,
        };
        if let Some(project) = previous {
            project.rest.push(member);
        } else {
            projects.push(Selection { id: id.into(), name: row.at(c.title)?, first: member, rest: Vec::new() });
        }
    }
    Ok(projects)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::sync::Arc;
    use std::time::Duration;

    use protocol::client::projects::Rename;
    use protocol::client::records::{AddTo, ProjectAdd, RepositoryChoice};
    use protocol::model::{Linking, Project, RepoOrigin, Repository, Rev};
    use rusqlite::functions::FunctionFlags;

    use super::*;
    use crate::store::tests::open_in;

    fn read(store: &Store) -> Selections {
        store.repository_selections(Instant::now() + Duration::from_secs(5), 4096).unwrap()
    }

    fn replace(store: &Store, project: &Project) {
        let id = &project.id;
        let plan = ProjectAdd {
            client_request_id: "replace".into(),
            project: AddTo::Edit {
                id: id.clone(),
                expected: project.rev,
                remove: vec!["original".into()],
                force: false,
            },
            repositories: ["web", "api"].map(|path| RepositoryChoice::Folder { path: format!("/{path}") }).into(),
            clones: None,
        };
        let additions = ["web", "api"].map(|name| Repository {
            id: name.into(),
            project_id: id.clone(),
            name: name.into(),
            short_name: None,
            origin: RepoOrigin::Checkout { path: format!("/{name}") },
            link: Linking::NoAddress,
            rev: Rev::default(),
            detached: false,
        });
        let qualified = BTreeMap::from([("api".into(), "service-api".into())]);
        store.finish_project(&plan, id, &additions, &qualified).unwrap();
        let rename = Rename { project: id.clone(), name: "Shared".into() };
        store.rename_project(&rename, None, None, || Ok(())).unwrap();
    }

    #[test]
    fn the_revision_pins_names_membership_and_the_default_across_a_replacement() {
        let dir = tempfile::tempdir().unwrap();
        let store = Arc::new(open_in(dir.path()));
        let project = store.add_project(&"b".into(), &"original".into(), "Before", "/original", 0).unwrap();
        let archived = store.add_project(&"c".into(), &"old".into(), "Shared", "/old", 0).unwrap();
        let before = read(&store);
        assert_eq!(before.through, store.current_rev().unwrap());

        // Commit on the writer while the reader takes its revision, before it asks for any project.
        let writer = Arc::downgrade(&store);
        {
            let reader = store.reader.lock();
            reader
                .create_scalar_function("edit", 1, FunctionFlags::SQLITE_UTF8, move |ctx| {
                    let store = writer.upgrade().unwrap();
                    replace(&store, &project);
                    store.set_archived(&archived.id, archived.rev, true).unwrap();
                    store.add_project(&"a".into(), &"new".into(), "Shared", "/new", 0).unwrap();
                    ctx.get::<i64>(0)
                })
                .unwrap();
            reader
                .execute_batch("CREATE TEMP VIEW counters AS SELECT name, edit(value) AS value FROM main.counters")
                .unwrap();
        }
        let held = read(&store);
        store.reader.lock().execute_batch("DROP VIEW temp.counters").unwrap();
        assert_eq!(held, before);

        let after = read(&store);
        assert!(after.through > before.through);
        assert_eq!(after.through, store.current_rev().unwrap());
        let [a, b] = after.projects.as_slice() else { panic!() };
        assert_eq!((&*a.name, &*b.name), ("Shared", "Shared"));
        assert_eq!((a.id.as_str(), b.id.as_str()), ("a", "b"));
        assert_eq!(a.first.id.as_str(), "new");
        assert_eq!(b.first.id.as_str(), "web");
        assert_eq!(b.first.origin.checkout(), Some("/web"));
        let [other] = b.rest.as_slice() else { panic!() };
        assert_eq!((other.id.as_str(), other.name.as_str()), ("api", "service-api"));
        assert_eq!(store.get_project(&b.id).unwrap().origin, b.first.origin);
        assert!(store.repository_in(&b.id, Some(&"original".into())).unwrap().detached);
    }

    #[test]
    fn a_missing_member_or_an_exhausted_budget_never_yields_a_partial_selection() {
        let dir = tempfile::tempdir().unwrap();
        let store = open_in(dir.path());
        store.add_project(&"a".into(), &"one".into(), "A", "/one", 0).unwrap();
        store.add_project(&"b".into(), &"two".into(), "B", &"b".repeat(512), 0).unwrap();
        let now = Instant::now();
        let until = now + Duration::from_secs(5);
        assert!(matches!(store.repository_selections(now, 4096), Err(StoreError::SelectionLimit)));
        assert!(matches!(store.repository_selections(until, 512), Err(StoreError::SelectionLimit)));
        store.holding_writes().execute("UPDATE repositories SET detached = 1 WHERE id = 'two'", []).unwrap();
        assert!(matches!(store.repository_selections(until, 4096), Err(StoreError::Database(_))));
    }
}
