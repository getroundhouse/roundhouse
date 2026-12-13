use std::collections::{BTreeMap, BTreeSet};

use protocol::model::{RepoUrl, Repository, RepositoryId};

use super::checking::Checked;
use crate::hub::Hub;

impl Hub {
    /// Reserve every natural name before choosing folders, including names qualified by an earlier add.
    /// An existing checkout or workspace keeps the path recorded for it.
    pub(super) fn qualified_names(&self, held: &[Repository], additions: &[Checked]) -> BTreeMap<RepositoryId, String> {
        let mut taken = BTreeSet::new();
        for repo in held {
            if let Some(short) = &repo.short_name {
                taken.insert(short.to_lowercase());
                taken.insert(repo.name.to_lowercase());
            }
        }
        let unqualified = || {
            held.iter()
                .filter(|repo| repo.short_name.is_none())
                .map(|repo| (repo, None))
                .chain(additions.iter().map(|row| (&row.repo, row.found.as_ref())))
        };
        let mut shared = BTreeSet::new();
        for (repo, _) in unqualified() {
            let name = repo.name.to_lowercase();
            if !taken.insert(name.clone()) {
                shared.insert(name);
            }
        }
        let mut qualified = BTreeMap::new();
        for (repo, found) in unqualified() {
            if !shared.contains(&repo.name.to_lowercase()) {
                continue;
            }
            let github = found
                .map(|f| f.said.repository.clone())
                .or_else(|| self.github_name_of(repo))
                .or_else(|| repo.origin.url().and_then(RepoUrl::on_github));
            let owner = github.as_ref().and_then(|name| name.as_str().split_once('/')).map(|(owner, _)| owner);
            let name = available(&repo.name, owner, &mut taken);
            qualified.insert(repo.id.clone(), name);
        }
        qualified
    }
}

fn available(name: &str, owner: Option<&str>, taken: &mut BTreeSet<String>) -> String {
    let base = owner.map_or_else(|| name.to_owned(), |owner| format!("{owner}-{name}"));
    if taken.insert(base.to_lowercase()) {
        return base;
    }
    let mut number = 1;
    loop {
        let candidate = format!("{base}-{number}");
        if taken.insert(candidate.to_lowercase()) {
            return candidate;
        }
        number += 1;
    }
}
