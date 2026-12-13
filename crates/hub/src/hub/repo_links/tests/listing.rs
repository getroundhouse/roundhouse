use protocol::client::ErrorCode;
use protocol::client::github_repositories::GithubRepositoryList;

use super::{holding, hub_reading, named};

/// One only its owner's account sees is private, and a search ignores case.
#[tokio::test]
async fn every_accounts_repositories_are_listed_together_searched_and_a_page_at_a_time() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, repositories, _, _github) = hub_reading(dir.path(), "https://gitlab.com/ada/elsewhere.git").await;
    let none = hub.github_repository_list(GithubRepositoryList::default()).await.unwrap_err();
    repositories.set("R_project", "example/project");
    repositories.set("R_mine", "ada/Mine");
    let picture = "https://avatars.githubusercontent.com/u/7?s=64&u=0123456789abcdef0123456789abcdef01234567&v=4";
    repositories.picture("R_mine", picture);
    repositories.picture("R_project", "https://avatars.githubusercontent.com/u/8?token=synthetic");
    repositories.show_only_to("R_mine", "a-token");
    for at in 0..60 {
        repositories.set(&format!("R_{at:02}"), &format!("many/r{at:02}"));
    }
    let ada = holding(&hub, "a-token", 7);
    let grace = holding(&hub, "g-token", 8);
    let list = |search: &str, after: Option<&str>| {
        hub.github_repository_list(GithubRepositoryList { search: search.into(), after: after.map(str::to_owned) })
    };

    let mine = list("MINE", None).await.unwrap();
    let project = list("example/", None).await.unwrap();
    let first = list("many/", None).await.unwrap();
    let rest = list("many/", first.after.as_deref()).await.unwrap();
    let nowhere = list("", Some("a page")).await.unwrap_err();

    let observed = |owner: &str| hub.observation_value::<crate::hub::GithubOwnerPicture>(&owner.into());
    assert_eq!(observed("ada").as_deref(), Some(picture));
    assert_eq!(observed("example"), None);
    assert_eq!(none.code, ErrorCode::Unavailable, "no account to ask as");
    let [seen] = &mine.repositories[..] else { panic!("{mine:?}") };
    assert_eq!((&seen.repository, seen.private, &seen.seen_by), (&named("ada/Mine"), true, &vec![ada.clone()]));
    let [both] = &project.repositories[..] else { panic!("{project:?}") };
    assert_eq!((both.id.as_str(), &both.seen_by), ("R_project", &vec![ada, grace]));
    assert_eq!((first.repositories.len(), first.after.as_deref()), (50, Some("50")));
    assert_eq!((rest.repositories.len(), rest.after), (10, None));
    assert_eq!(rest.repositories[0].repository, named("many/r50"));
    assert_eq!(nowhere.code, ErrorCode::InvalidRequest);
    assert_eq!(repositories.queries(), 2, "a page each account, read once for every search within a minute");
}
