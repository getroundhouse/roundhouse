use anyhow::bail;
use client_core::Connection;
use protocol::model::{BranchName, Workspace};

use crate::args::WorkspaceCmd;
use crate::run::short;

/// A full ID wins over a name, and a name wins over an abbreviated ID. Ties need a longer ID.
fn matching<'a, T>(
    choices: impl Iterator<Item = &'a T> + Clone,
    query: &str,
    fields: impl Fn(&T) -> (&str, &str),
) -> Vec<&'a T> {
    let exact = choices.clone().filter(|item| fields(item).0 == query).collect::<Vec<_>>();
    if !exact.is_empty() {
        return exact;
    }
    let named = choices.clone().filter(|item| fields(item).1 == query).collect::<Vec<_>>();
    if !named.is_empty() {
        return named;
    }
    choices.filter(|item| fields(item).0.starts_with(query)).collect()
}

fn resolve_repository(
    listed: &protocol::client::records::Projects,
    project: &str,
    repository: Option<&str>,
) -> anyhow::Result<(protocol::model::ProjectId, Option<protocol::model::RepositoryId>)> {
    let matches = matching(listed.projects.iter(), project, |p| (p.id.as_str(), &p.name));
    let found = match matches.as_slice() {
        [one] => *one,
        [] => bail!("no project matches {project}. Add one with `roundhouse repo add <path>`"),
        _ => bail!("more than one project matches {project}. Use its ID."),
    };
    let choices = listed.repositories.iter().filter(|r| r.project_id == found.id).collect::<Vec<_>>();
    let matching = match repository {
        Some(name) => matching(choices.iter().copied(), name, |r| (r.id.as_str(), &r.name)),
        None => choices.clone(),
    };
    let repository_id = match matching.as_slice() {
        [one] => Some(one.id.clone()),
        [] if choices.is_empty() && repository.is_none() => None,
        _ => {
            let names = choices.iter().map(|r| format!("{} ({})", r.name, short(r.id.as_str()))).collect::<Vec<_>>();
            bail!("choose one repository with --repository from {}", names.join(", "))
        }
    };
    Ok((found.id.clone(), repository_id))
}

fn create_workspace(
    client: &Connection,
    project: &str,
    repository: Option<&str>,
    name: Option<String>,
    base: Option<String>,
) -> anyhow::Result<()> {
    let listed = client.call(protocol::client::records::ProjectList)?;
    let (project_id, repository_id) = resolve_repository(&listed, project, repository)?;
    let workspace = client.call(protocol::client::workspaces::WorkspaceCreate {
        project_id,
        repository_id,
        name,
        base_ref: base,
        client_request_id: Some(client_core::new_request_id()),
    })?;
    println!("{}", workspace.name);
    println!("  path    {}", workspace.path.unwrap_or_default());
    println!("  branch  {}", workspace.branch);
    println!("  base    {}", workspace.base_ref.unwrap_or_default());
    Ok(())
}

pub(crate) fn workspace_command(client: &Connection, command: WorkspaceCmd) -> anyhow::Result<()> {
    match command {
        WorkspaceCmd::Create { project, repository, name, base } => {
            create_workspace(client, &project, repository.as_deref(), name, base)?;
        }
        WorkspaceCmd::List { all } => {
            for workspace in client.workspace_list(all)? {
                println!(
                    "{}  {}  {:?}  {}  {}",
                    short(workspace.id.as_str()),
                    workspace.name,
                    workspace.status,
                    workspace.path.unwrap_or_default(),
                    workspace.title.as_deref().unwrap_or_default()
                );
            }
        }
        WorkspaceCmd::Archive { workspace, force } => {
            let found = find_workspace(client, &workspace)?;
            client.workspace_archive(&found.id, force)?;
            println!("archived {}. Branch {} was kept", found.name, found.branch);
        }
        WorkspaceCmd::Restore { workspace } => {
            let found = find_workspace(client, &workspace)?;
            let restored = client.workspace_restore(&found.id)?;
            println!("restored {} at {}", restored.name, restored.path.unwrap_or_default());
        }
        WorkspaceCmd::Rename { workspace, title } => {
            let found = find_workspace(client, &workspace)?;
            let renamed = client.workspace_rename(&found.id, &title)?;
            println!("renamed {} to {}", renamed.name, renamed.label());
        }
        WorkspaceCmd::Status { workspace } => {
            let found = find_workspace(client, &workspace)?;
            let status = client.workspace_status(&found.id)?;
            println!("on {}", status.branch.as_ref().map_or("detached HEAD", BranchName::as_str));
            for file in status.files {
                println!("{}  {}", file.status, file.path);
            }
        }
        WorkspaceCmd::Diff { workspace } => {
            let found = find_workspace(client, &workspace)?;
            let diff = client.workspace_diff(&found.id)?;
            print!("{}", diff.patch);
            if diff.truncated {
                eprintln!("(some untracked files were left out)");
            }
        }
    }
    Ok(())
}

pub(crate) fn find_workspace(client: &Connection, query: &str) -> anyhow::Result<Workspace> {
    let workspaces = client.workspace_list(true)?;
    let mut matches: Vec<_> = workspaces.iter().filter(|w| w.name == query || w.id.as_str() == query).collect();
    if matches.is_empty() {
        matches = workspaces.iter().filter(|w| w.id.as_str().starts_with(query)).collect();
    }
    match matches.as_slice() {
        [one] => Ok((*one).clone()),
        [] => bail!("no workspace matches {query}"),
        many => bail!("{query} matches {} workspaces. Use more of the ID", many.len()),
    }
}

#[cfg(test)]
mod tests {
    use protocol::client::records::Projects;
    use protocol::model::{Repository, Rev};

    use super::resolve_repository;

    #[test]
    fn creating_a_workspace_only_needs_a_repository_when_theres_a_choice() {
        let project = protocol::fixtures::project("site");
        let repo = |id: &str, name: &str| Repository {
            id: id.into(),
            project_id: project.id.clone(),
            name: name.into(),
            short_name: None,
            origin: project.origin.clone(),
            link: project.link.clone(),
            rev: Rev::default(),
        };
        let mut listed = Projects { projects: vec![project.clone()], repositories: vec![] };
        assert_eq!(resolve_repository(&listed, "site", None).unwrap().1, None, "a hub before repositories");
        listed.repositories.push(repo("1234", "web"));
        assert_eq!(resolve_repository(&listed, "site", None).unwrap().1, Some("1234".into()));
        listed.repositories.push(repo("5678", "api"));
        assert!(resolve_repository(&listed, "site", None).unwrap_err().to_string().contains("--repository"));
        assert_eq!(resolve_repository(&listed, "site", Some("api")).unwrap().1, Some("5678".into()));
        assert_eq!(resolve_repository(&listed, "site", Some("12")).unwrap().1, Some("1234".into()));
        listed.projects.push(protocol::fixtures::project("site-2"));
        listed.projects[0].name = "site-".into();
        assert_eq!(resolve_repository(&listed, "site-", Some("web")).unwrap().0, project.id);
        listed.repositories.push(repo("api-prefix", "12"));
        assert_eq!(resolve_repository(&listed, "site", Some("api")).unwrap().1, Some("5678".into()));
        assert_eq!(resolve_repository(&listed, "site", Some("12")).unwrap().1, Some("api-prefix".into()));
        assert!(resolve_repository(&listed, "sit", None).unwrap_err().to_string().contains("more than one project"));
        listed.repositories.push(repo("9012", "api"));
        assert!(resolve_repository(&listed, "site", Some("api")).is_err());
        assert!(resolve_repository(&listed, "site", Some("missing")).is_err());
    }
}
