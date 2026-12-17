use anyhow::bail;
use client_core::{Connection, RepositorySelection};
use protocol::model::{BranchName, Workspace, by_id_or_name};

use crate::args::WorkspaceCmd;
use crate::run::short;

fn resolve_repository(
    listed: &[RepositorySelection],
    project: &str,
    repository: Option<&str>,
) -> anyhow::Result<(protocol::model::ProjectId, Option<protocol::model::RepositoryId>)> {
    let matches = by_id_or_name(listed.iter(), project, |p| (p.id.as_str(), &p.name));
    let found = match matches.as_slice() {
        [one] => *one,
        [] => bail!("no project matches {project}. Add one with `roundhouse repo add <path>`"),
        _ => bail!("more than one project matches {project}. Use its ID."),
    };
    let choices = &found.repositories;
    let matching = match repository {
        Some(name) => by_id_or_name(choices.iter(), name, |r| (r.id.as_str(), &r.name)),
        None => choices.iter().collect(),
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
    (project, repository): (&str, Option<&str>),
    name: Option<String>,
    base: Option<String>,
    provider: Option<String>,
) -> anyhow::Result<()> {
    let listed = client.repository_selections()?;
    let (project_id, repository_id) = resolve_repository(&listed, project, repository)?;
    let workspace = client.call(protocol::client::workspaces::WorkspaceCreate {
        project_id,
        repository_id,
        name,
        base_ref: base,
        client_request_id: Some(client_core::new_request_id()),
        provider: provider.map(protocol::model::ProviderName::from),
    })?;
    println!("{}", workspace.name);
    println!("  path    {}", workspace.path.unwrap_or_default());
    println!("  branch  {}", workspace.branch);
    println!("  base    {}", workspace.base_ref.unwrap_or_default());
    Ok(())
}

pub(crate) fn workspace_command(client: &Connection, command: WorkspaceCmd) -> anyhow::Result<()> {
    match command {
        WorkspaceCmd::Create { project, repository, name, base, provider } => {
            create_workspace(client, (&project, repository.as_deref()), name, base, provider)?;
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
            println!("renamed {} to {}", found.name, renamed.title);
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
    use client_core::RepositorySelection;
    use protocol::client::repositories::Member;

    use super::resolve_repository;

    #[test]
    fn creating_a_workspace_only_needs_a_repository_when_theres_a_choice() {
        let project = protocol::fixtures::project("site");
        let repo = |id: &str, name: &str| Member { id: id.into(), name: name.into(), origin: project.origin.clone() };
        let selection = |id: &str| RepositorySelection {
            id: id.into(),
            name: id.into(),
            repositories: vec![],
            origin: project.origin.clone(),
        };
        let mut listed = vec![selection("site")];
        assert_eq!(resolve_repository(&listed, "site", None).unwrap().1, None, "a hub before repositories");
        listed[0].repositories.push(repo("1234", "web"));
        assert_eq!(resolve_repository(&listed, "site", None).unwrap().1, Some("1234".into()));
        listed[0].repositories.push(repo("5678", "api"));
        assert_eq!(
            resolve_repository(&listed, "site", None).unwrap_err().to_string(),
            "choose one repository with --repository from web (1234), api (5678)"
        );
        assert_eq!(resolve_repository(&listed, "site", Some("api")).unwrap().1, Some("5678".into()));
        assert_eq!(resolve_repository(&listed, "site", Some("12")).unwrap().1, Some("1234".into()));
        listed.push(selection("site-2"));
        listed[0].name = "site-".into();
        assert_eq!(resolve_repository(&listed, "site-", Some("web")).unwrap().0, project.id);
        listed[0].repositories.push(repo("api-prefix", "12"));
        assert_eq!(resolve_repository(&listed, "site", Some("api")).unwrap().1, Some("5678".into()));
        assert_eq!(resolve_repository(&listed, "site", Some("12")).unwrap().1, Some("api-prefix".into()));
        assert!(resolve_repository(&listed, "sit", None).unwrap_err().to_string().contains("more than one project"));
        listed[0].repositories.push(repo("9012", "api"));
        assert!(resolve_repository(&listed, "site", Some("api")).is_err());
        assert!(resolve_repository(&listed, "site", Some("missing")).is_err());
        listed[1].name = "site-".into();
        assert!(resolve_repository(&listed, "site-", None).unwrap_err().to_string().contains("more than one project"));
        assert!(resolve_repository(&listed, "missing", None).unwrap_err().to_string().contains("no project matches"));
        listed[1].name = "site".into();
        listed[0].repositories.push(repo("another", "1234"));
        assert_eq!(resolve_repository(&listed, "site", Some("1234")).unwrap(), (project.id, Some("1234".into())));
    }
}
