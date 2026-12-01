use client_core::fake_hub::{RepositoriesSaid, World};
use protocol::client::github_repositories::GithubRepositorySeen;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::GithubRepositoryName;

use super::conversation;
use super::github::{FEB_3_MS, ada, hold, northwind, sending};

pub(in crate::gallery) fn repositories_seen() -> World {
    let mut world = with_two_accounts();
    let seen = |id: &str, repository: &'static str, private, seen_by: &[&str]| GithubRepositorySeen {
        id: id.into(),
        repository: GithubRepositoryName::named(repository),
        private,
        seen_by: seen_by.iter().map(|account| (*account).into()).collect(),
    };
    let (ada, northwind) = ("github-0001", "github-0002");
    world.github_says.repositories = RepositoriesSaid::Listed(vec![
        seen("R_badges", "ada/badges", false, &[ada]),
        seen("R_notes", "ada/notes", true, &[ada]),
        seen("R_ledger", "northwind/ledger", true, &[northwind]),
        seen("R_signals", "northwind/signals", false, &[ada, northwind]),
        seen("R_timetable", "railway-club/timetable", false, &[ada]),
    ]);
    world
}

pub(in crate::gallery) fn repository_gone() -> World {
    let mut world = repositories_seen();
    let why = "GitHub has no such repository that any connected account can see";
    world.github_says.adding_refused = Some(ApiError::new(ErrorCode::NotFound, why));
    world
}

pub(in crate::gallery) fn repositories_reading() -> World {
    let mut world = with_two_accounts();
    world.github_says.repositories = RepositoriesSaid::Reading;
    world
}

pub(in crate::gallery) fn repositories_unread() -> World {
    let mut world = with_two_accounts();
    world.github_says.repositories = RepositoriesSaid::Failed("GitHub answered 503 Service Unavailable");
    world
}

fn with_two_accounts() -> World {
    let mut world = conversation();
    world.github = Some(sending(&ada().account));
    hold(&mut world, vec![ada(), northwind(FEB_3_MS)]);
    world
}
