use protocol::model::{CommitId, InstanceId, ProviderName, RepoId};
use rusqlite::{OptionalExtension, Row, params};

use super::super::{ByColumn, Columns, OneValue, Store, StoreError, columns, lock, text_of};
use super::instance_rows::{InstanceStage, record_instance};

/// A project's base image that was built.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BaseImage {
    pub id: InstanceId,
    /// The newest of the project's default branch as the image was built.
    pub commit: CommitId,
    pub built_at_ms: i64,
}

columns! {
    struct BaseImageColumns { id = "b.instance_id", commit = "b.commit_id", built_at_ms = "b.built_at_ms" }
}

fn base_image_from_row(row: &Row<'_>) -> rusqlite::Result<BaseImage> {
    let c = BaseImageColumns::at(0);
    Ok(BaseImage {
        id: row.at::<String>(c.id)?.into(),
        commit: row.at::<String>(c.commit)?.into(),
        built_at_ms: row.at(c.built_at_ms)?,
    })
}

/// The project's on the provider that were built, the newest first. Two built in the same millisecond are in the
/// order their builds began, which is the order of their rows.
const BUILT: &str = "FROM base_images AS b JOIN instances AS i ON i.id = b.instance_id \
                     WHERE b.repo_id = ?1 AND i.provider = ?2 AND i.stage = ?3 AND b.built_at_ms IS NOT NULL \
                     ORDER BY b.built_at_ms DESC, b.rowid DESC";

impl Store {
    /// Records the instance a project's base image is to be built on, as being made, before its provider is asked for
    /// it. It stays so until the image is built, so a hub that starts destroys one whose build the last hub left.
    pub fn base_image_building(
        &self,
        id: &InstanceId,
        project: &RepoId,
        provider: &ProviderName,
    ) -> Result<(), StoreError> {
        let now = self.clock.now_ms();
        self.lasting(|tx| {
            record_instance(tx, id, provider, InstanceStage::Creating, now)?;
            let insert = "INSERT INTO base_images (instance_id, repo_id) VALUES (?1, ?2)";
            tx.execute(insert, params![id.as_str(), project.as_str()])?;
            Ok(())
        })
    }

    /// Its provider has made the instance a base image, of the project at `commit`.
    pub fn base_image_built(&self, id: &InstanceId, commit: &CommitId) -> Result<(), StoreError> {
        let now = self.clock.now_ms();
        let (creating, ready) = (text_of(&InstanceStage::Creating), text_of(&InstanceStage::Ready));
        self.lasting(|tx| {
            tx.execute(
                "UPDATE base_images SET commit_id = ?1, built_at_ms = ?2 WHERE instance_id = ?3",
                params![commit.as_str(), now, id.as_str()],
            )?;
            tx.execute(
                "UPDATE instances SET stage = ?1 WHERE id = ?2 AND stage = ?3",
                params![ready, id.as_str(), creating],
            )?;
            Ok(())
        })
    }

    /// The newest of the project's on the provider that was built, which a new workspace there is a copy of.
    pub fn current_base_image(
        &self,
        project: &RepoId,
        provider: &ProviderName,
    ) -> Result<Option<BaseImage>, StoreError> {
        let conn = lock(&self.reader);
        let sql = format!("SELECT {} {BUILT} LIMIT 1", BaseImageColumns::LIST);
        let ready = text_of(&InstanceStage::Ready);
        let current = conn.query_row(&sql, params![project.as_str(), provider.as_str(), ready], base_image_from_row);
        Ok(current.optional()?)
    }

    /// The project's on the provider that were built, but for the newest two: the one a new workspace is a copy of,
    /// and the one before it, kept to go back to.
    pub fn base_images_past_keeping(
        &self,
        project: &RepoId,
        provider: &ProviderName,
    ) -> Result<Vec<InstanceId>, StoreError> {
        let conn = lock(&self.reader);
        let mut statement = conn.prepare_cached(&format!("SELECT b.instance_id {BUILT} LIMIT -1 OFFSET 2"))?;
        let ready = text_of(&InstanceStage::Ready);
        let rows = statement.query_map(params![project.as_str(), provider.as_str(), ready], OneValue::read)?;
        let past: Vec<String> = rows.collect::<rusqlite::Result<_>>()?;
        Ok(past.into_iter().map(InstanceId::from).collect())
    }
}
