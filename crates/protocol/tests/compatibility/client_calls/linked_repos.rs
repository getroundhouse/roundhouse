use protocol::client::github_repositories::{GithubRepositories, GithubRepositoryList, GithubRepositorySeen};
use protocol::client::{ClientRequest, ClientResponse};
use protocol::frame;
use protocol::model::GithubRepositoryName;

use super::{answered, asked};

#[test]
fn listing_the_repositories_the_hubs_accounts_can_see_keeps_its_form() {
    let next = GithubRepositoryList { search: "round".into(), after: Some("50".into()) };
    let seen = GithubRepositorySeen {
        id: "R_kgDOJbBqvw".into(),
        repository: GithubRepositoryName::named("getroundhouse/roundhouse"),
        private: false,
        seen_by: vec!["ada-account".into(), "grace-account".into()],
    };

    asked(
        ClientRequest::GithubRepositoryList(next),
        r#"{"method":"github_repository_list","search":"round","after":"50"}"#,
    );
    let bare = frame::decode::<ClientRequest>(br#"{"method":"github_repository_list"}"#).unwrap();
    assert_eq!(bare, ClientRequest::GithubRepositoryList(GithubRepositoryList::default()));
    answered(
        ClientResponse::GithubRepositories(GithubRepositories { repositories: vec![seen], after: None }),
        r#"{"result":"github_repositories","repositories":[{"id":"R_kgDOJbBqvw","repository":"getroundhouse/roundhouse","private":false,"seen_by":["ada-account","grace-account"]}]}"#,
    );
}
