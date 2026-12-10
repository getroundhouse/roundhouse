use std::collections::HashMap;
use std::sync::Arc;

use hub::{Hub, WorkerLink, WorkerOpener};
use parking_lot::Mutex;
use protocol::model::{ChangeSummary, CommitId, InstanceId, Observation, Observed, WorkspaceId};

use super::types::World;
use crate::worker::{WorkerConfig, WorkerHandle, WorktreeFilesState, spawn_worker};

pub(super) fn base_files_state(world: &World) -> WorktreeFilesState {
    WorktreeFilesState {
        worktree: world.worktree.clone(),
        worktree_folders: world.worktree_folders.clone(),
        worktree_files: world.worktree_files.clone(),
        worktree_texts: world.worktree_texts.clone(),
        worktree_videos: world.worktree_videos.clone(),
        base_files: world.base_files.clone(),
        diff: None,
        setup_log: String::new(),
        worker_reads: None,
    }
}

pub(super) fn dynamic_worker_opener(
    workers: Arc<Mutex<HashMap<WorkspaceId, WorkerHandle>>>,
    configs: Arc<Mutex<HashMap<WorkspaceId, WorkerConfig>>>,
    default_files: WorktreeFilesState,
) -> WorkerOpener {
    Arc::new(move |hub, workspace_id, instance_id| {
        let (link, end) = hub.open_in_memory_worker(workspace_id.clone(), instance_id)?;
        let config = configs
            .lock()
            .get(&workspace_id)
            .cloned()
            .unwrap_or_else(|| WorkerConfig { files: default_files.clone(), ..WorkerConfig::default() });
        let handle = spawn_worker(end, config);
        workers.lock().insert(workspace_id, handle);
        Ok(link)
    })
}

pub(super) fn build_worker_configs(
    world: &World,
    default_files: &WorktreeFilesState,
) -> HashMap<WorkspaceId, WorkerConfig> {
    world
        .workspaces
        .iter()
        .map(|workspace| {
            let mut files = default_files.clone();
            files.diff = world.diffs.get(&workspace.id).cloned();
            files.setup_log = world.setup_logs.get(&workspace.id).cloned().unwrap_or_default();
            files.worker_reads = world.worker_reads.get(&workspace.id).cloned();
            let seeded_terminals = world
                .terminals
                .iter()
                .filter(|(t, _)| t.workspace_id == workspace.id)
                .map(|(t, shows)| (t.id.clone(), t.opened_at_ms, shows.clone()))
                .collect();
            let initial_agents = world
                .sessions
                .iter()
                .filter(|s| s.workspace_id == workspace.id)
                .filter_map(|s| s.agent_capabilities.as_ref().map(|caps| (s.id.clone(), caps.run)))
                .collect();
            let watched_changes = world.observations.iter().rev().find_map(|obs| match obs {
                Observation::WorkspaceLines { workspace_id, lines: Observed::Current { value }, .. }
                    if workspace_id == &workspace.id =>
                {
                    Some(ChangeSummary {
                        base_commit: CommitId::from(""),
                        files: Vec::new(),
                        lines: *value,
                        left_out: 0,
                    })
                }
                _ => None,
            });
            (
                workspace.id.clone(),
                WorkerConfig { files, seeded_terminals, initial_agents, branches: None, watched_changes },
            )
        })
        .collect()
}

#[expect(clippy::unwrap_used, reason = "attaching in-memory workers and seeding terminals panics loudly on failure")]
pub(super) async fn attach_workers_and_terminals(
    hub: &Arc<Hub>,
    world: &World,
    worker_configs: &Mutex<HashMap<WorkspaceId, WorkerConfig>>,
    workers: &Mutex<HashMap<WorkspaceId, WorkerHandle>>,
) -> HashMap<WorkspaceId, Arc<WorkerLink>> {
    let mut links = HashMap::new();
    for workspace in &world.workspaces {
        let Some(config) = worker_configs.lock().get(&workspace.id).cloned() else { continue };
        if config.seeded_terminals.is_empty() && config.initial_agents.is_empty() {
            continue;
        }
        let (link, end) = hub
            .attach_in_memory_worker(workspace.id.clone(), InstanceId::from(workspace.instance_id.as_str()))
            .await
            .unwrap();
        let handle = spawn_worker(end, config);
        workers.lock().insert(workspace.id.clone(), handle);
        links.insert(workspace.id.clone(), link);
    }
    for (terminal, _) in &world.terminals {
        if let Some(link) = links.get(&terminal.workspace_id) {
            hub.seed_terminal(terminal.clone(), link, false).await.unwrap();
        }
    }
    links
}
