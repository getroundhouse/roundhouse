use protocol::comparison::{BaseMenu, LocalBase, UpdateBase};
use protocol::model::PullRequestNumber;

use super::Selection;

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Base {
    Pr(PullRequestNumber),
    Ref(String),
    Commit,
}

impl Base {
    pub fn label(&self) -> String {
        match self {
            Self::Pr(n) => format!("#{}", n.get()),
            Self::Ref(name) => short(name).to_owned(),
            Self::Commit => "Last commit".into(),
        }
    }

    pub fn local(&self) -> bool {
        matches!(self, Self::Ref(name) if name.starts_with("refs/heads/"))
    }

    pub fn branch(name: &str) -> Self {
        Self::Ref(format!("refs/heads/{name}"))
    }

    pub fn named(name: &str) -> Self {
        match name {
            "HEAD" => Self::Commit,
            name if name.starts_with("refs/") => Self::Ref(name.to_owned()),
            name if name.starts_with("origin/") => Self::Ref(format!("refs/remotes/{name}")),
            name if matches!(name.len(), 40 | 64) && name.bytes().all(|b| b.is_ascii_hexdigit()) => {
                Self::Ref(name.to_owned())
            }
            name => Self::branch(name),
        }
    }
}

fn short(name: &str) -> &str {
    ["refs/heads/", "refs/remotes/", "refs/tags/"]
        .into_iter()
        .find_map(|prefix| name.strip_prefix(prefix))
        .unwrap_or(name)
}

pub fn can_update(local: &LocalBase) -> bool {
    local.behind > 0 && local.ahead == 0 && !local.in_use
}

pub fn local_status(local: &LocalBase) -> String {
    let branch = &local.branch;
    if local.behind > 0 && !can_update(local) {
        format!("Can’t fast-forward {branch}")
    } else if local.behind > 0 {
        let commits = if local.behind == 1 { "commit" } else { "commits" };
        format!("{} {commits} behind origin/{branch}", local.behind)
    } else if local.ahead > 0 {
        format!("Ahead of origin/{branch}")
    } else {
        format!("Up to date with origin/{branch}")
    }
}

pub type Choice = (Base, &'static str);

pub fn update(local: &LocalBase) -> Option<UpdateBase> {
    can_update(local).then(|| UpdateBase {
        branch: local.branch.clone(),
        head: local.head.clone(),
        upstream: local.upstream.clone(),
    })
}

pub fn references(menu: &BaseMenu) -> Vec<Choice> {
    let choices = &menu.choices;
    let mut rows = Vec::new();
    if let Some(commit) = &choices.commit {
        rows.push((Base::Ref(commit.to_string()), "Commit"));
    }
    for (names, prefix, kind) in [
        (&menu.workspaces, "refs/heads/", "Workspace"),
        (&choices.branches, "refs/heads/", "Local"),
        (&choices.remotes, "refs/remotes/", "Remote"),
        (&choices.tags, "refs/tags/", "Tag"),
    ] {
        for name in names {
            rows.push((Base::Ref(format!("{prefix}{name}")), kind));
        }
    }
    rows
}

impl Selection {
    pub fn options(&self, menu: &BaseMenu) -> Vec<Choice> {
        let mut rows = Vec::new();
        let mut add = |base: Base, kind| {
            if base != Base::Commit && !rows.iter().any(|(found, _)| *found == base) {
                rows.push((base, kind));
            }
        };
        if self.tip() > 1 {
            add(self.at(self.tip() - 1), "Parent");
        }
        let choices = &menu.choices;
        if let Some(local) = &choices.local {
            add(Base::branch(&local.branch), "Local");
        }
        if self.stacked() {
            add(self.root.clone(), "Stack base");
        }
        if let Some(name) = &choices.default {
            add(Base::named(name), "Default");
        }
        add(self.default.clone(), if choices.default.is_some() { "Workspace base" } else { "Default" });
        if !self.stacked() {
            for name in menu.workspaces.iter().filter(|name| **name != self.branch).take(3) {
                add(Base::branch(name), "Workspace");
            }
        }
        add(self.base.clone(), "");
        rows
    }
}
