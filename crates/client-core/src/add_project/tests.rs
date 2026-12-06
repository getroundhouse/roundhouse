use protocol::client::github_repositories::{GithubRepositories, GithubRepositoryList, GithubRepositorySeen};
use protocol::client::records::{RepoAddLinked, RepoToAdd};
use protocol::client::{ApiError, ErrorCode};
use protocol::fixtures::{github_account, github_user, observed};
use protocol::model::{GithubAccount, GithubRepositoryName, Records, RepoUrl};

use super::*;
use crate::ClientError;
use crate::records::HubRecords;

fn seen(id: &str, repository: &'static str) -> GithubRepositorySeen {
    GithubRepositorySeen {
        id: id.into(),
        repository: GithubRepositoryName::named(repository),
        private: false,
        seen_by: vec!["g1".into()],
    }
}

#[expect(clippy::unnecessary_wraps, reason = "as `AddProject::read` takes a reply, which can be a failure")]
fn page(ids: &[&str], after: Option<&str>) -> Result<GithubRepositories, ClientError> {
    let repositories = ids.iter().map(|id| seen(id, "ada/notes")).collect();
    Ok(GithubRepositories { repositories, after: after.map(str::to_owned) })
}

fn unavailable(message: &str) -> ClientError {
    ClientError::Api(ApiError::new(ErrorCode::Unavailable, message))
}

fn ids(adding: &AddProject) -> Vec<&str> {
    adding.listed().repositories().iter().map(|seen| seen.id.as_str()).collect()
}

fn read_and_picked() -> AddProject {
    let (mut adding, ask) = AddProject::open(true);
    adding.read(&ask.unwrap(), page(&["R_a", "R_b"], None));
    adding.choose("R_a".into());
    adding
}

#[spec_link::spec("sidebar/add-project.md", "the-list-says-why-it-has-no-repositories-to-show")]
#[spec_link::spec("sidebar/add-project.md", "with-no-github-account-connected-the-list-says-so-with-open-settings")]
#[test]
fn it_asks_for_every_repository_as_it_opens_and_for_nothing_with_no_account_to_list_as() {
    let (with, ask) = AddProject::open(true);
    let (without, none) = AddProject::open(false);

    assert_eq!(with.listed(), &Listed::Reading);
    assert_eq!(ask.unwrap().request, GithubRepositoryList { search: String::new(), after: None });
    assert_eq!(without.listed(), &Listed::NoAccount);
    assert_eq!(none, None);
}

#[spec_link::spec(
    "sidebar/add-project.md",
    "typing-in-the-search-narrows-the-list-to-the-repositories-with-what-s-typed-in-their-owner-or-name"
)]
#[test]
fn a_search_is_asked_once_typing_pauses_and_a_reply_to_one_typed_over_is_dropped() {
    let (mut adding, first) = AddProject::open(true);
    adding.read(&first.unwrap(), page(&["R_a", "R_b"], None));

    let typed = adding.search_typed("no").unwrap();
    let ask_no = adding.pause_ended(typed.turn).unwrap();
    let again = adding.search_typed("not").unwrap();
    let before_the_pause = adding.pause_ended(typed.turn);
    let ask_not = adding.pause_ended(again.turn).unwrap();
    adding.read(&ask_not, page(&["R_b"], None));
    adding.read(&ask_no, page(&["R_a"], None));

    assert_eq!(typed.wait, SEARCH_PAUSE);
    assert_eq!(ask_no.request.search, "no");
    assert_eq!(before_the_pause, None, "more was typed before the first pause ended");
    assert_eq!(ask_not.request.search, "not");
    assert_eq!(ids(&adding), ["R_b"], "the reply to the search typed over is dropped");
    assert_eq!(adding.search_typed("not"), None, "the same search isn't asked again");
}

#[spec_link::spec("sidebar/add-project.md", "a-long-list-is-read-a-page-at-a-time")]
#[test]
fn the_list_pages_once_at_a_time_as_its_end_is_reached_until_the_hub_has_no_more() {
    let (mut adding, first) = AddProject::open(true);
    adding.read(&first.unwrap(), page(&["R_a"], Some("50")));

    let more = adding.more().unwrap();
    let while_on_its_way = adding.more();
    adding.read(&more, page(&["R_b"], None));

    assert_eq!(more.request.after.as_deref(), Some("50"));
    assert_eq!(while_on_its_way, None);
    assert_eq!(ids(&adding), ["R_a", "R_b"]);
    assert!(!adding.listed().has_more());
    assert_eq!(adding.more(), None, "the hub has no more");
}

#[spec_link::spec("sidebar/add-project.md", "the-list-says-why-it-has-no-repositories-to-show")]
#[spec_link::spec("sidebar/add-project.md", "a-long-list-is-read-a-page-at-a-time", unconfirmed)]
#[test]
fn a_page_that_fails_keeps_what_was_read_and_says_why_and_one_that_fails_first_is_tried_again() {
    let (mut adding, first) = AddProject::open(true);
    let first = first.unwrap();
    adding.read(&first, Err(unavailable("GitHub didn't answer")));
    let failed = adding.listed().clone();
    let again = adding.try_again().unwrap();
    adding.read(&again, page(&["R_a"], Some("50")));
    let more = adding.more().unwrap();
    adding.read(&more, Err(unavailable("GitHub didn't answer")));

    assert_eq!(failed, Listed::Failed("Couldn't list the repositories: GitHub didn't answer".to_owned()));
    assert_eq!(again.request, first.request);
    assert_eq!(ids(&adding), ["R_a"]);
    assert_eq!(adding.failure(), Some("Couldn't list more of the repositories: GitHub didn't answer"));
    assert_eq!(adding.more(), None, "scrolling to the end again doesn't ask again");
    assert_eq!(adding.try_again(), None, "only a list that failed is tried again");
}

#[spec_link::spec("sidebar/add-project.md", "add-or-return-adds-the-repository-picked-or-the-address-typed")]
#[test]
fn what_was_picked_is_added_by_its_id_and_an_address_typed_is_added_in_its_place() {
    let mut picked = read_and_picked();
    let mut typed = read_and_picked();
    typed.address_typed(" https://gitlab.com/ada/notes.git ");

    let by_id = picked.add();
    let by_address = typed.add();

    assert_eq!(by_id, Some(RepoAddLinked { repository: RepoToAdd::Github { id: "R_a".into() } }));
    let url = RepoUrl::try_from("https://gitlab.com/ada/notes.git".to_owned()).unwrap();
    assert_eq!(by_address, Some(RepoAddLinked { repository: RepoToAdd::Address { url } }));
    assert_eq!(typed.chosen(), None, "the address replaces what was picked");
    assert!(picked.adding() && !picked.can_add(), "nothing else is added meanwhile");
    assert_eq!(picked.add(), None);
}

#[spec_link::spec(
    "sidebar/add-project.md",
    "add-or-return-adds-the-repository-picked-or-the-address-typed",
    unconfirmed
)]
#[test]
fn picking_empties_the_address_and_a_new_search_keeps_the_pick_only_while_it_lists_it() {
    let mut adding = read_and_picked();
    adding.address_typed("https://gitlab.com/ada/notes.git");
    adding.choose("R_b".into());
    let kept = adding.search_typed("b").and_then(|typed| adding.pause_ended(typed.turn)).unwrap();
    adding.read(&kept, page(&["R_b"], None));
    let picked_then = adding.chosen().cloned();
    let gone = adding.search_typed("a").and_then(|typed| adding.pause_ended(typed.turn)).unwrap();
    adding.read(&gone, page(&["R_a"], None));

    assert_eq!(picked_then, Some("R_b".into()));
    assert_eq!(adding.chosen(), None);
    assert!(!adding.can_add(), "neither an address nor a pick");
}

#[spec_link::spec("sidebar/add-project.md", "when-adding-fails-the-dialog-says-why-under-the-address-and-stays-open")]
#[test]
fn an_address_that_cant_be_one_and_a_refusal_each_say_why_and_a_project_already_there_is_returned() {
    let mut credential = read_and_picked();
    credential.address_typed("https://ada:ghp_secret@github.com/ada/notes.git");
    let mut refused = read_and_picked();
    let mut there = read_and_picked();

    let not_sent = credential.add();
    refused.add().unwrap();
    let not_added = refused.added(Err(ClientError::Api(ApiError::new(ErrorCode::NotFound, "no account sees it"))));
    there.add().unwrap();
    let project = protocol::fixtures::repo("r1");
    let shown = there.added(Ok(project.clone()));

    assert_eq!(not_sent, None);
    assert_eq!(credential.failure(), Some("Couldn't add the project: a repository's address can't hold a credential"));
    assert_eq!(not_added, None);
    assert_eq!(refused.failure(), Some("Couldn't add the project: no account sees it"));
    assert!(refused.can_add(), "it can be added again");
    assert_eq!(shown, Some(project));
}

#[spec_link::spec(
    "sidebar/add-project.md",
    "each-repository-s-row-names-it-and-the-accounts-that-can-see-it",
    unconfirmed
)]
#[test]
fn the_accounts_that_see_a_repository_are_named_as_github_calls_them_or_by_number_until_its_known() {
    let account = |id: &str, number: u64| GithubAccount { user: github_user(number), ..github_account(id) };
    let gone = GithubAccount { held_login: None, ..account("g3", 3) };
    let mut held = HubRecords::default();
    held.apply_list(Records {
        github_accounts: vec![account("g1", 1), account("g2", 7)],
        observations: vec![observed::username("g1", "ada")],
        ..Records::default()
    });
    let named = held.snapshot();
    let mut left = HubRecords::default();
    left.apply_list(Records { github_accounts: vec![gone], ..Records::default() });
    let repository = GithubRepositorySeen { seen_by: vec!["g1".into(), "g2".into(), "g9".into()], ..seen("R", "a/b") };

    assert_eq!(who_can_see(&named, &repository), "ada, #7", "one the records don't hold is left out");
    assert!(accounts_connected(&named));
    assert!(!accounts_connected(&left.snapshot()), "an account whose login has gone lists nothing");
    assert!(!accounts_connected(&HubRecords::default().snapshot()));
}

#[spec_link::spec("sidebar/add-project.md", "a-long-list-is-read-a-page-at-a-time", unconfirmed)]
#[test]
fn a_next_page_is_asked_only_of_the_search_the_list_shows_and_what_it_failed_with_goes_with_that_list() {
    let (mut adding, first) = AddProject::open(true);
    adding.read(&first.unwrap(), page(&["R_a"], Some("50")));
    let typed = adding.search_typed("no").unwrap();
    let before_its_first_page = adding.more();
    let ask_no = adding.pause_ended(typed.turn).unwrap();
    let still_before = adding.more();
    adding.read(&ask_no, page(&["R_b"], Some("50")));
    let more = adding.more().unwrap();
    adding.read(&more, Err(unavailable("GitHub didn't answer")));
    let failed_then = adding.failure().map(str::to_owned);
    let again = adding.search_typed("not").and_then(|typed| adding.pause_ended(typed.turn)).unwrap();
    adding.read(&again, page(&["R_c"], None));

    assert_eq!(before_its_first_page, None, "the list shows the earlier search's pages");
    assert_eq!(still_before, None);
    assert_eq!(more.request, GithubRepositoryList { search: "no".to_owned(), after: Some("50".to_owned()) });
    assert_eq!(failed_then.as_deref(), Some("Couldn't list more of the repositories: GitHub didn't answer"));
    assert_eq!(adding.failure(), None, "it went with the list it was of");
    assert_eq!(ids(&adding), ["R_c"]);
}

#[spec_link::spec("sidebar/add-project.md", "down-and-up-in-the-search-move-the-pick-through-the-list-a-row-at-a-time")]
#[test]
fn the_pick_moves_a_row_at_a_time_from_the_first_stays_in_the_list_and_reads_more_at_its_end() {
    let (mut adding, first) = AddProject::open(true);
    let before_any_row = adding.step(Toward::Next);
    adding.read(&first.unwrap(), page(&["R_a", "R_b"], Some("50")));
    let up_with_none = adding.step(Toward::Previous);
    adding.address_typed("https://gitlab.com/ada/notes.git");

    let down = adding.step(Toward::Next).unwrap();
    let picked_first = adding.chosen().cloned();
    let to_last = adding.step(Toward::Next).unwrap();
    let past_last = adding.step(Toward::Next).unwrap();
    let up = adding.step(Toward::Previous).unwrap();
    let past_first = adding.step(Toward::Previous).unwrap();

    assert_eq!((before_any_row, up_with_none), (None, None));
    assert_eq!((down.at, down.more), (0, None));
    assert_eq!(picked_first, Some("R_a".into()));
    assert_eq!(
        adding.add(),
        Some(RepoAddLinked { repository: RepoToAdd::Github { id: "R_a".into() } }),
        "in place of the address"
    );
    assert_eq!(to_last.at, 1);
    assert_eq!(
        to_last.more.map(|ask| ask.request.after),
        Some(Some("50".to_owned())),
        "the last row reads the next page"
    );
    assert_eq!((past_last.at, past_last.more), (1, None), "once, while it's on its way");
    assert_eq!((up.at, past_first.at), (0, 0));
}
