/// The secret of the ticket the hub last gave, until a worker dials with it, and the key of the worker it admitted,
/// which it admits again only by that key, as `protocol::dialing` says. NULL for neither.
pub(super) const WORKER_TICKETS: &str = r"
    ALTER TABLE instances ADD COLUMN ticket TEXT;
    ALTER TABLE instances ADD COLUMN worker_key TEXT;
";

/// The instances kept as base images, each a project's, on its instance's provider. `commit_id` and `built_at_ms` are
/// NULL while one is being built. A row goes with its instance's, which is the hub's record that a provider has it.
pub(super) const BASE_IMAGES: &str = r"
    CREATE TABLE base_images (
        instance_id TEXT PRIMARY KEY REFERENCES instances(id) ON DELETE CASCADE,
        repo_id TEXT NOT NULL REFERENCES repos(id) ON DELETE CASCADE,
        commit_id TEXT,
        built_at_ms INTEGER
    );
    CREATE INDEX base_images_by_repo ON base_images(repo_id);
";
