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

/// An image made by an earlier hub prepared only the first repository. An unfinished one has no commits.
pub(super) const IMAGE_COMMITS: &str = r"
    ALTER TABLE base_images RENAME COLUMN repo_id TO project_id;
    ALTER TABLE base_images RENAME COLUMN commit_id TO commits;
    UPDATE base_images SET commits = json_object(
        (SELECT id FROM repositories WHERE project_id = base_images.project_id AND position = 0), commits
    ) WHERE commits IS NOT NULL;
";

/// History and logs outlive discarded instances. A retained image can be selected without changing its build date.
pub(super) const PROJECT_MACHINES: &str = r"
    CREATE TABLE project_machines (
        project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
        provider TEXT NOT NULL,
        settings TEXT NOT NULL,
        PRIMARY KEY(project_id, provider)
    );
    ALTER TABLE base_images ADD COLUMN selected INTEGER NOT NULL DEFAULT 0;
    CREATE TABLE image_builds (
        id TEXT PRIMARY KEY,
        project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
        provider TEXT NOT NULL,
        started INTEGER NOT NULL,
        ended INTEGER,
        allocated_bytes INTEGER,
        reason TEXT NOT NULL,
        commits TEXT,
        output TEXT NOT NULL DEFAULT '',
        error TEXT
    );
    CREATE INDEX builds_by_project ON image_builds(project_id, provider);
    INSERT INTO image_builds(id,project_id,provider,started,ended,reason,commits)
        SELECT b.instance_id,b.project_id,i.provider,i.created_at_ms,b.built_at_ms,'Image build',b.commits
        FROM base_images b JOIN instances i ON b.instance_id=i.id;
    CREATE VIEW project_image_history AS SELECT h.project_id,h.started,h.rowid AS sequence,
        json_object('id',h.id,'provider',h.provider,'started_at_ms',h.started,'ended_at_ms',h.ended,
            'allocated_bytes',h.allocated_bytes,'reason',h.reason,'commits',json(coalesce(h.commits,'{}')),
            'output',substr(h.output,-1024),'error',h.error,
            'state',CASE
                WHEN h.error IS NOT NULL THEN 'failed'
                WHEN h.ended IS NULL AND b.instance_id IS NULL THEN 'failed'
                WHEN h.ended IS NULL THEN 'building'
                WHEN i.stage='destroying' THEN 'removal_pending'
                WHEN i.stage IS NOT 'ready' THEN 'removed'
                WHEN h.id=(SELECT b2.instance_id FROM base_images b2 JOIN instances i2 ON i2.id=b2.instance_id
                    WHERE b2.project_id=h.project_id AND i2.provider=h.provider AND i2.stage='ready'
                        AND b2.built_at_ms IS NOT NULL
                    ORDER BY b2.selected DESC,b2.built_at_ms DESC,b2.rowid DESC LIMIT 1) THEN 'current'
                ELSE 'available' END) AS details
        FROM image_builds h LEFT JOIN base_images b ON b.instance_id=h.id LEFT JOIN instances i ON i.id=h.id;
    CREATE TRIGGER image_build_recorded AFTER INSERT ON image_builds BEGIN
        UPDATE projects SET name=name WHERE id=NEW.project_id;
    END;
    CREATE TRIGGER image_build_changed AFTER UPDATE ON image_builds BEGIN
        UPDATE projects SET name=name WHERE id=NEW.project_id;
    END;
    CREATE TRIGGER image_removed AFTER DELETE ON base_images BEGIN
        UPDATE projects SET name=name WHERE id=OLD.project_id;
    END;
";
