use std::cmp::Reverse;

use protocol::model::{Workspace, WorkspaceId, WorkspaceStatus};

use super::Palette;
use super::commands::Group;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Choice {
    Heading(String),
    Workspace(WorkspaceId),
    Run(usize),
    Search,
    Commands,
}

pub(super) fn archived(w: &Workspace) -> bool {
    matches!(w.status, WorkspaceStatus::Archived | WorkspaceStatus::Restoring)
}

impl Palette {
    pub(super) fn number(&self, w: &Workspace) -> Option<String> {
        use protocol::model::Observed;
        if let Some(link) = w.pull_request_linked() {
            return Some(format!("#{}", link.number));
        }
        match self.records.workspace_pull_request(&w.id) {
            Observed::Current { value } | Observed::AsOf { value, .. } => {
                value.map(|pr| format!("#{}", pr.own.pull_request.number.get()))
            }
            Observed::NotKnown | Observed::Unknown => None,
        }
    }
}

/// Exact names, branches and PRs before substring matches within each archive state.
pub(super) fn rank(w: &Workspace, pr: Option<&str>, query: &str) -> Option<(bool, bool, Reverse<i64>)> {
    let name = w.name.to_lowercase();
    let branch = w.branch.as_str().to_lowercase();
    let pr = pr.unwrap_or_default();
    let exact = name == query || branch == query || pr == query || pr.strip_prefix('#') == Some(query);
    (exact
        || name.contains(query)
        || branch.contains(query)
        || w.label().to_lowercase().contains(query)
        || pr.contains(query))
    .then(|| (archived(w), !exact, Reverse(w.last_active_at_ms())))
}

impl Palette {
    pub(super) fn accepts(&self, w: &Workspace) -> bool {
        self.archive.lists(w.status) && self.project.as_ref().is_none_or(|p| p == &w.project_id)
    }

    fn recent_choices(&self) -> Vec<Choice> {
        let mut rows = Vec::new();
        let mut recent: Vec<_> = self
            .records
            .workspaces()
            .iter()
            .filter(|w| self.accepts(w) && Some(&w.id) != self.current.as_ref())
            .collect();
        recent.sort_by_key(|w| {
            (
                self.recent.iter().rev().position(|id| id == &w.id).unwrap_or(usize::MAX),
                archived(w),
                Reverse(w.last_active_at_ms()),
            )
        });
        section(&mut rows, "Recent workspaces", recent.into_iter().take(5).map(|w| Choice::Workspace(w.id.clone())));
        rows.push(Choice::Heading("Quick actions".into()));
        if let Some(i) = self.commands.iter().position(|c| c.action.as_any().is::<crate::NewWorkspace>()) {
            rows.push(Choice::Run(i));
        }
        rows.extend([Choice::Search, Choice::Commands]);
        rows
    }

    fn command_groups(&self, rows: &mut Vec<Choice>, found: &[Choice], query: &str) {
        let group = |group| {
            found
                .iter()
                .filter(move |choice| matches!(choice, Choice::Run(i) if self.commands[*i].group == group))
                .cloned()
        };
        if let Some(w) = self.current.as_ref().and_then(|id| self.records.workspace(id)) {
            let project = self.records.project(&w.project_id).map_or("", |p| p.name.as_str());
            section(rows, &format!("In {}   ·   {project}", w.name), group(Group::Workspace));
        }
        let search = "search transcripts".contains(query).then_some(Choice::Search);
        section(rows, "Roundhouse", group(Group::App).chain(search));
        section(rows, "Switch hubs", group(Group::Cycle));
        section(rows, "Go to hub", group(Group::Destination));
    }

    pub(super) fn quick(&self) -> Vec<Choice> {
        let input = self.text.trim();
        let only = input.starts_with('>');
        let query = input.trim_start_matches('>').trim().to_lowercase();
        let mut rows = Vec::new();
        if input.is_empty() {
            return self.recent_choices();
        }
        let mut workspaces = Vec::new();
        if !only {
            for w in self.records.workspaces().iter().filter(|w| self.accepts(w)) {
                if let Some(key) = rank(w, self.number(w).as_deref(), &query) {
                    workspaces.push((key, Choice::Workspace(w.id.clone())));
                }
            }
            workspaces.sort_by_key(|(key, _)| *key);
        }
        let mut commands = Vec::new();
        for (i, command) in self.commands.iter().enumerate() {
            let name = command.name.trim_end_matches('…').to_lowercase();
            if name.contains(&query) || command.matches_group(&query) {
                commands.push((name != query, Choice::Run(i)));
            }
        }
        commands.sort_by_key(|(partial, _)| *partial);
        let first = commands.first().is_some_and(|(partial, _)| !partial)
            && workspaces.first().is_none_or(|((_, partial, _), _)| *partial);
        let commands = commands.into_iter().map(|(_, c)| c).collect::<Vec<_>>();
        if only {
            self.command_groups(&mut rows, &commands, &query);
        } else if first {
            section(&mut rows, "Commands", commands.iter().cloned());
        }
        section(&mut rows, "Workspaces", workspaces.into_iter().map(|(_, w)| w));
        if !first && !only {
            section(&mut rows, "Commands", commands.into_iter());
        }
        if rows.is_empty() {
            rows.push(Choice::Heading(
                if only { "No matching commands" } else { "No matching workspaces or commands" }.into(),
            ));
        }
        if !only {
            rows.push(Choice::Search);
        }
        rows
    }
}

fn section(rows: &mut Vec<Choice>, title: &str, choices: impl Iterator<Item = Choice>) {
    let mut choices = choices.peekable();
    if choices.peek().is_some() {
        rows.push(Choice::Heading(title.into()));
        rows.extend(choices);
    }
}
