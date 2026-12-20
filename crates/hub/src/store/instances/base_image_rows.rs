use std::collections::BTreeMap;

use protocol::model::{CommitId, InstanceId, ProjectId, ProviderName, RepositoryId};
use rusqlite::{OptionalExtension, Row, params};

use super::super::{ByColumn, Columns, OneValue, Store, StoreError, columns, json_at, lock, text_of};
use super::instance_rows::{InstanceStage, record_instance};

/// A project's base image that was built.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BaseImage {
    pub id: InstanceId,
    /// The default branch of each repository when the worker prepared it. Later additions have no entry.
    pub commits: BTreeMap<RepositoryId, CommitId>,
    pub built_at_ms: i64,
}

columns! {
    struct BaseImageColumns { id = "b.instance_id", commits = "b.commits", built_at_ms = "b.built_at_ms" }
}

fn base_image_from_row(row: &Row<'_>) -> rusqlite::Result<BaseImage> {
    let c = BaseImageColumns::at(0);
    Ok(BaseImage {
        id: row.at::<String>(c.id)?.into(),
        commits: json_at(row, c.commits)?.ok_or(rusqlite::Error::InvalidQuery)?,
        built_at_ms: row.at(c.built_at_ms)?,
    })
}

/// The project's on the provider that were built, the newest first. Two built in the same millisecond are in the
/// order their builds began, which is the order of their rows.
const BUILT: &str = "FROM base_images AS b JOIN instances AS i ON i.id = b.instance_id \
                     WHERE b.project_id = ?1 AND i.provider = ?2 AND i.stage = ?3 AND b.built_at_ms IS NOT NULL \
                     ORDER BY b.selected DESC, b.built_at_ms DESC, b.rowid DESC";

impl Store {
    /// Records the instance a project's base image is to be built on, as being made, before its provider is asked for
    /// it. It stays so until the image is built, so a hub that starts destroys one whose build the last hub left.
    #[cfg(test)]
    pub fn base_image_building(
        &self,
        id: &InstanceId,
        project: &ProjectId,
        provider: &ProviderName,
    ) -> Result<(), StoreError> {
        self.begin_image(id, project, provider, "First build")
    }

    pub(crate) fn begin_image(
        &self,
        id: &InstanceId,
        project: &ProjectId,
        provider: &ProviderName,
        reason: &str,
    ) -> Result<(), StoreError> {
        let now = self.clock.now_ms();
        self.lasting_checked(|tx| {
            super::super::repos::check_membership(tx, project, None)?;
            if !super::super::providers::accepts(tx, provider.as_str(), project.as_str(), None)? {
                return Err(StoreError::ProviderUnavailable);
            }
            record_instance(tx, id, provider, InstanceStage::Creating, now)?;
            let insert = "INSERT INTO base_images (instance_id, project_id) VALUES (?1, ?2)";
            tx.execute(insert, params![id.as_str(), project.as_str()])?;
            tx.execute(
                "INSERT INTO image_builds(id,project_id,provider,started,reason) VALUES(?,?,?,?,?)",
                params![id.as_str(), project.as_str(), provider.as_str(), now, reason],
            )?;
            Ok(())
        })
    }

    pub fn base_image_built(
        &self,
        id: &InstanceId,
        commits: &BTreeMap<RepositoryId, CommitId>,
        allocated_bytes: Option<u64>,
    ) -> Result<(), StoreError> {
        let now = self.clock.now_ms();
        let commits = serde_json::to_string(commits)?;
        let (creating, ready) = (text_of(&InstanceStage::Creating), text_of(&InstanceStage::Ready));
        self.lasting(|tx| {
            let release = "UPDATE base_images SET selected=0 WHERE selected=1
                AND project_id=(SELECT project_id FROM image_builds WHERE id=?1)
                AND instance_id IN (SELECT id FROM instances
                    WHERE provider=(SELECT provider FROM image_builds WHERE id=?1))";
            tx.execute(release, [id.as_str()])?;
            let finished = "UPDATE image_builds SET ended=?, commits=?, allocated_bytes=? WHERE id=?";
            tx.execute(
                finished,
                params![now, commits, allocated_bytes.and_then(|bytes| i64::try_from(bytes).ok()), id.as_str()],
            )?;
            tx.execute(
                "UPDATE base_images SET commits = ?1, built_at_ms = ?2 WHERE instance_id = ?3",
                params![commits, now, id.as_str()],
            )?;
            tx.execute(
                "UPDATE instances SET stage = ?1 WHERE id = ?2 AND stage = ?3",
                params![ready, id.as_str(), creating],
            )?;
            Ok(())
        })
    }

    /// The selected build or, by default, the newest completed build. Its disk may have gone since.
    pub fn current_base_image(
        &self,
        project: &ProjectId,
        provider: &ProviderName,
    ) -> Result<Option<BaseImage>, StoreError> {
        let conn = lock(&self.reader);
        let sql = format!("SELECT {} {BUILT} LIMIT 1", BaseImageColumns::LIST);
        let ready = text_of(&InstanceStage::Ready);
        let current = conn.query_row(&sql, params![project.as_str(), provider.as_str(), ready], base_image_from_row);
        Ok(current.optional()?)
    }

    /// In the same order as `current_base_image`. Only the provider can say which disks still exist.
    pub fn base_images_newest_first(
        &self,
        project: &ProjectId,
        provider: &ProviderName,
    ) -> Result<Vec<InstanceId>, StoreError> {
        let conn = lock(&self.reader);
        let mut statement = conn.prepare_cached(&format!("SELECT b.instance_id {BUILT}"))?;
        let ready = text_of(&InstanceStage::Ready);
        let rows = statement.query_map(params![project.as_str(), provider.as_str(), ready], OneValue::read)?;
        let ids: Vec<String> = rows.collect::<rusqlite::Result<_>>()?;
        Ok(ids.into_iter().map(InstanceId::from).collect())
    }
}
