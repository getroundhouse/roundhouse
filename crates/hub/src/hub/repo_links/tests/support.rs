//! Linking the hub's repository as the hub does once GitHub has said which repository it is, without asking GitHub,
//! for the tests of what goes by the link.

use protocol::model::{AddressForm, GithubRepositoryId, RepoLink, RepoUrl};

use crate::hub::{GithubRepository, Hub};

/// Links the hub's repository, `r`, whose address `url` names a repository on github.com, to it, by the ID `R_` and
/// its name, with what GitHub says of it.
pub(crate) fn linked_on_github(hub: &Hub, url: &RepoUrl) {
    let repository = url.on_github().expect("an address on github.com");
    let id = GithubRepositoryId::from(format!("R_{repository}"));
    let link = RepoLink::Github { id: id.clone(), by: AddressForm::of(url) };
    hub.store.link_repo(&"r".into(), url, &link).unwrap();
    let said = protocol::fixtures::github_repository_said(repository.as_str());
    hub.observations.keep_as_read::<GithubRepository>(id, said, 0);
}

/// Has a worker on the hub's machine read that the checkout of the hub's repository, `r`, fetches from `url`, an
/// address on github.com, and links it, as [`linked_on_github`] does.
pub(crate) fn read_and_linked(hub: &Hub, url: &RepoUrl) {
    hub.store.read_repo_url(&"r".into(), "/repo", Some(url)).unwrap();
    linked_on_github(hub, url);
}
