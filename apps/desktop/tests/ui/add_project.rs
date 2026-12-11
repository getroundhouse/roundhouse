//! `pairing.rs` has the dialog on a remote hub.

use client_core::add_project::SEARCH_PAUSE;
use gpui_kit::{ScrollDelta, TestAppContext, point, px};
use protocol::fixtures::{github_account, observed};
use test_hub::{GithubRepositories, GithubScript, TestHub};

use crate::support::Ui;

/// Picking it again closes the dialog on the project already there.
#[gpui_kit::test]
fn a_repository_picked_is_added_by_its_link_once_and_an_address_typed_by_itself(cx: &mut TestAppContext) {
    let repos = GithubRepositories::default();
    repos.set("R_notes", "ada/notes");
    repos.set("R_signals", "ada/signals");
    let hub = with_an_account(repos);
    let mut ui = Ui::open_on(cx, &hub);

    for _ in 0..2 {
        ui.click("add-project");
        ui.wait("the repositories ada can see", |ui| ui.has("github-repository-R_signals"));
        ui.click("github-repository-R_signals");
        ui.click("add-project-confirm");
        ui.wait("the dialog to close once it's added", |ui| !ui.has_dialog());
    }
    // The project reaches the window with the hub's records, after the dialog closes on the hub's answer.
    ui.wait("the project in the records", |ui| !ui.view().records().repos().is_empty());
    let picked = ui.view().records().repos().to_vec();
    ui.click("add-project");
    ui.click("add-project-address");
    ui.input("https://gitlab.com/ada/elsewhere.git");
    ui.press("enter");
    ui.wait("the dialog to close once it's added", |ui| !ui.has_dialog());
    ui.wait("the second project in the records", |ui| ui.view().records().repos().len() > 1);

    let [signals] = &picked[..] else { panic!("added once: {picked:?}") };
    assert_eq!((signals.name.as_str(), signals.origin.checkout()), ("signals", None));
    let names: Vec<String> = ui.view().records().repos().iter().map(|repo| repo.name.clone()).collect();
    assert_eq!(names.len(), 2, "{names:?}");
    assert!(names.contains(&"elsewhere".to_owned()), "{names:?}");
}

#[gpui_kit::test]
fn down_in_the_search_picks_what_it_found_and_return_adds_it(cx: &mut TestAppContext) {
    let repos = GithubRepositories::default();
    repos.set("R_notes", "ada/notes");
    repos.set("R_signals", "ada/signals");
    let hub = with_an_account(repos);
    let mut ui = Ui::open_on(cx, &hub);
    ui.click("add-project");
    ui.wait("the repositories ada can see", |ui| ui.has("github-repository-R_notes"));

    ui.input("sig");
    ui.cx.executor().advance_clock(SEARCH_PAUSE);
    ui.wait("what the search finds", |ui| !ui.has("github-repository-R_notes"));
    ui.press("down");
    ui.press("enter");
    ui.wait("the dialog to close once it's added", |ui| !ui.has_dialog());
    ui.wait("the project in the records", |ui| !ui.view().records().repos().is_empty());

    let names: Vec<String> = ui.view().records().repos().iter().map(|repo| repo.name.clone()).collect();
    assert_eq!(names, ["signals"]);
}

#[gpui_kit::test]
fn the_list_reads_the_next_page_as_its_end_is_scrolled_to(cx: &mut TestAppContext) {
    let repos = GithubRepositories::default();
    for at in 0..60 {
        repos.set(&format!("R_{at:02}"), &format!("many/r{at:02}"));
    }
    let hub = with_an_account(repos);
    let mut ui = Ui::open_on(cx, &hub);
    ui.click("add-project");
    ui.wait("the first page", |ui| ui.has("github-repository-R_00"));

    ui.scroll("add-project-list", ScrollDelta::Pixels(point(px(0.0), px(-100_000.0))));
    ui.wait("the next page's last", |ui| {
        ui.scroll("add-project-list", ScrollDelta::Pixels(point(px(0.0), px(-100_000.0))));
        ui.has("github-repository-R_59")
    });

    assert!(!ui.has("github-repositories-more"), "the hub has no more");
}

#[gpui_kit::test]
fn what_fails_is_said_in_the_dialog_which_stays_open(cx: &mut TestAppContext) {
    let repos = GithubRepositories::default();
    repos.set("R_notes", "ada/notes");
    repos.fail(true);
    let hub = with_an_account(repos.clone());
    let mut ui = Ui::open_on(cx, &hub);

    ui.click("add-project");
    ui.wait("why there's no list", |ui| ui.has("add-project-unlisted"));
    repos.fail(false);
    ui.click("add-project-try-again");
    ui.wait("the list", |ui| ui.has("github-repository-R_notes"));
    repos.hide("R_notes", true);
    ui.click("github-repository-R_notes");
    ui.click("add-project-confirm");
    ui.wait("why it wasn't added", |ui| ui.has("add-project-failure"));

    assert!(ui.has_dialog());
    assert!(ui.view().records().repos().is_empty());
    assert!(ui.on("add-project-confirm"), "it can be tried again");
}

#[gpui_kit::test]
fn a_search_is_asked_once_typing_pauses(cx: &mut TestAppContext) {
    let repos = GithubRepositories::default();
    repos.set("R_notes", "ada/notes");
    repos.set("R_signals", "ada/signals");
    let hub = with_an_account(repos);
    let asked = hub.asked();
    let mut ui = Ui::open_on(cx, &hub);
    ui.click("add-project");
    ui.wait("every repository", |ui| ui.has("github-repository-R_notes"));

    for key in ["s", "i", "g"] {
        ui.input(key);
        ui.frame();
    }
    let while_typing = asked.count("github_repository_list");
    ui.cx.executor().advance_clock(SEARCH_PAUSE);
    ui.wait("what the search finds", |ui| !ui.has("github-repository-R_notes"));

    assert_eq!(while_typing, 1, "only the list as it opened");
    assert_eq!(asked.count("github_repository_list"), 2);
    let last = asked.last("github_repository_list").unwrap();
    assert_eq!(last["search"], "sig");
    assert!(ui.has("github-repository-R_signals"));
}

#[gpui_kit::test]
fn an_account_named_while_the_dialog_is_open_is_named_in_its_rows(cx: &mut TestAppContext) {
    let repos = GithubRepositories::default();
    repos.set("R_ledger", "northwind/ledger");
    let hub =
        TestHub::builder().github_script(GithubScript { repositories: Some(repos), ..Default::default() }).build();
    hub.github().add_account_with_token(&github_account("g1"), "tok-g1");
    let mut ui = Ui::open_on(cx, &hub);
    ui.click("add-project");
    ui.wait("the repository, seen by the account's number", |ui| ui.texts_shown().contains("#1"));

    hub.observe(observed::username("g1", "ada"));

    ui.wait("the account's name", |ui| ui.texts_shown().contains("ada"));
    assert!(ui.has_dialog());
}

#[gpui_kit::test]
fn with_no_github_account_it_offers_to_connect_one(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let asked = hub.asked();
    let mut ui = Ui::open_on(cx, &hub);

    ui.click("add-project");
    ui.wait("why there's no list", |ui| ui.has("add-project-no-account"));
    ui.click("add-project-connect");
    ui.wait("Settings", |ui| ui.has("settings-page-git"));

    assert!(!ui.has_dialog());
    assert_eq!(asked.count("github_repository_list"), 0, "nothing to ask as");
}

/// Create, at the sidebar's top, is off until there's one to make a workspace in.
#[gpui_kit::test]
fn a_folder_here_is_added_from_the_dialog_and_add_project_stays_to_add_another(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let folder = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(folder.path().join(".git")).unwrap();
    let path = folder.path().to_path_buf();
    let mut ui = Ui::open_on(cx, &hub);
    assert!(ui.view().records().repos().is_empty());
    assert!(ui.off("create"), "with no project to make a workspace in");

    ui.click("add-project");
    ui.click("add-project-folder");
    ui.cx.simulate_path_prompt_response(move |_| Some(vec![path]));

    ui.wait("the repository", |ui| ui.view().records().repos().len() == 1);
    assert!(!ui.has_dialog());
    assert!(ui.has("add-project"), "it's still there to add another");
    assert!(ui.on("create"), "with a project to make one in");
}

fn with_an_account(repositories: GithubRepositories) -> TestHub {
    let hub = TestHub::builder()
        .github_script(GithubScript { repositories: Some(repositories), ..Default::default() })
        .build();
    hub.github().add_account_with_token(&github_account("g1"), "tok-g1");
    hub.observe(observed::username("g1", "ada"));
    hub
}
