use protocol::model::{CommitId, InstanceId, ProviderName, RepoId};
use rusqlite::{OptionalExtension, params};

use super::super::{OneValue, Store, StoreError, lock, text_of};
use super::instance_rows::{InstanceStage, record_instance};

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
    ) -> Result<Option<InstanceId>, StoreError> {
        let conn = lock(&self.reader);
        let sql = "SELECT b.instance_id FROM base_images AS b JOIN instances AS i ON i.id = b.instance_id \
                   WHERE b.repo_id = ?1 AND i.provider = ?2 AND i.stage = ?3 AND b.built_at_ms IS NOT NULL \
                   ORDER BY b.built_at_ms DESC, b.instance_id DESC LIMIT 1";
        let ready = text_of(&InstanceStage::Ready);
        let current: Option<String> =
            conn.query_row(sql, params![project.as_str(), provider.as_str(), ready], OneValue::read).optional()?;
        Ok(current.map(InstanceId::from))
    }
}
