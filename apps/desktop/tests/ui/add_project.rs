//! Add project's dialog: a repository picked from those the hub's GitHub accounts can see, searching them, an address
//! on another host, a folder on this machine, and what it says when something fails. `pairing.rs` has it on a remote
//! hub.

use client_core::add_project::SEARCH_PAUSE;
use client_core::fake_hub::{RepositoriesSaid, World};
use gpui_kit::{ScrollDelta, TestAppContext, point, px};
use protocol::client::github_repositories::GithubRepositorySeen;
use protocol::fixtures::{github_account, observed};
use protocol::model::{GithubRepositoryName, Observation, Observed, Rev};

use crate::support::{FakeHub, Stack, Ui};

/// One the list shows is added by its link, with no checkout, and closes the dialog. Picking it again closes the dialog
/// on the project already there, and an address on another host is added by itself.
#[gpui_kit::test]
fn a_repository_picked_is_added_by_its_link_once_and_an_address_typed_by_itself(cx: &mut TestAppContext) {
    let stack = Stack::new();
    let github = stack.start_hub_listing_stand_in_github();
    github.repositories.set("R_notes", "ada/notes");
    github.repositories.set("R_signals", "ada/signals");
    let mut ui = Ui::open(cx, &stack);

    for _ in 0..2 {
        ui.click("add-project");
        ui.wait("the repositories ada can see", |ui| ui.has("github-repository-R_signals"));
        ui.click("github-repository-R_signals");
        ui.click("add-project-confirm");
        ui.wait("the dialog to close once it's added", |ui| !ui.has_dialog());
    }
    // The dialog closes on the hub's answer, and the project reaches the window with the hub's records after it.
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

/// A search typed, then Down and Return, adds what it found, with no pointer.
#[gpui_kit::test]
fn down_in_the_search_picks_what_it_found_and_return_adds_it(cx: &mut TestAppContext) {
    let stack = Stack::new();
    let github = stack.start_hub_listing_stand_in_github();
    github.repositories.set("R_notes", "ada/notes");
    github.repositories.set("R_signals", "ada/signals");
    let mut ui = Ui::open(cx, &stack);
    ui.click("add-project");
    ui.wait("the repositories ada can see", |ui| ui.has("github-repository-R_notes"));

    ui.input("sig");
    ui.cx.executor().advance_clock(SEARCH_PAUSE);
    ui.wait("what the search finds", |ui| !ui.has("github-repository-R_notes"));
    ui.press("down");
    ui.press("enter");
    ui.wait("the dialog to close once it's added", |ui| !ui.has_dialog());
    // The dialog closes on the hub's answer, and the project reaches the window with the hub's records after it.
    ui.wait("the project in the records", |ui| !ui.view().records().repos().is_empty());

    let names: Vec<String> = ui.view().records().repos().iter().map(|repo| repo.name.clone()).collect();
    assert_eq!(names, ["signals"]);
}

/// A list longer than the hub's page is read a page at a time, the next once it's scrolled to.
#[gpui_kit::test]
fn the_list_reads_the_next_page_as_its_end_is_scrolled_to(cx: &mut TestAppContext) {
    let stack = Stack::new();
    let github = stack.start_hub_listing_stand_in_github();
    for at in 0..60 {
        github.repositories.set(&format!("R_{at:02}"), &format!("many/r{at:02}"));
    }
    let mut ui = Ui::open(cx, &stack);
    ui.click("add-project");
    ui.wait("the first page", |ui| ui.has("github-repository-R_00"));

    ui.scroll("add-project-list", ScrollDelta::Pixels(point(px(0.), px(-100_000.))));
    ui.wait("the next page's last", |ui| {
        ui.scroll("add-project-list", ScrollDelta::Pixels(point(px(0.), px(-100_000.))));
        ui.has("github-repository-R_59")
    });

    assert!(!ui.has("github-repositories-more"), "the hub has no more");
}

/// What fails is said in the dialog, which stays open: GitHub not answering the list, which can be asked again, and a
/// repository no account can see any more as it's added.
#[gpui_kit::test]
fn what_fails_is_said_in_the_dialog_which_stays_open(cx: &mut TestAppContext) {
    let stack = Stack::new();
    let github = stack.start_hub_listing_stand_in_github();
    github.repositories.set("R_notes", "ada/notes");
    github.repositories.fail(true);
    let mut ui = Ui::open(cx, &stack);

    ui.click("add-project");
    ui.wait("why there's no list", |ui| ui.has("add-project-unlisted"));
    github.repositories.fail(false);
    ui.click("add-project-try-again");
    ui.wait("the list", |ui| ui.has("github-repository-R_notes"));
    github.repositories.hide("R_notes", true);
    ui.click("github-repository-R_notes");
    ui.click("add-project-confirm");
    ui.wait("why it wasn't added", |ui| ui.has("add-project-failure"));

    assert!(ui.has_dialog());
    assert!(ui.view().records().repos().is_empty());
    assert!(ui.on("add-project-confirm"), "it can be tried again");
}

/// Typing a search asks the hub once typing pauses, not at every key.
#[gpui_kit::test]
fn a_search_is_asked_once_typing_pauses(cx: &mut TestAppContext) {
    let mut world = with_an_account();
    world.github_says.repositories =
        RepositoriesSaid::Listed(vec![seen("R_notes", "ada/notes"), seen("R_signals", "ada/signals")]);
    let asked = world.asked.clone();
    let fake = FakeHub::holding(world);
    let mut ui = Ui::open_on(cx, &fake);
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

/// An account GitHub names while the dialog is open is named in its rows, in place of its user's number.
#[gpui_kit::test]
fn an_account_named_while_the_dialog_is_open_is_named_in_its_rows(cx: &mut TestAppContext) {
    let mut world = World::default();
    world.github_accounts.push(github_account("g1"));
    world.github_says.repositories = RepositoriesSaid::Listed(vec![seen("R_ledger", "northwind/ledger")]);
    let fake = FakeHub::holding(world);
    let mut ui = Ui::open_on(cx, &fake);
    ui.click("add-project");
    ui.wait("the repository, seen by the account's number", |ui| ui.texts_shown().contains("#1"));

    // Newer than anything the fake hub listed, as the hub's next notice would be.
    let username = Observed::Current { value: "ada".into() };
    ui.view().feed().unwrap().take_observation(Observation::GithubUsername {
        account: "g1".into(),
        username,
        rev: Rev::new(1_000),
    });

    ui.wait("the account's name", |ui| ui.texts_shown().contains("ada"));
    assert!(ui.has_dialog());
}

/// With no GitHub account, the dialog says so, and offers Git in Settings, where one is connected.
#[gpui_kit::test]
fn with_no_github_account_it_offers_to_connect_one(cx: &mut TestAppContext) {
    let world = World::default();
    let asked = world.asked.clone();
    let fake = FakeHub::holding(world);
    let mut ui = Ui::open_on(cx, &fake);

    ui.click("add-project");
    ui.wait("why there's no list", |ui| ui.has("add-project-no-account"));
    ui.click("add-project-connect");
    ui.wait("Settings", |ui| ui.has("settings-page-git"));

    assert!(!ui.has_dialog());
    assert_eq!(asked.count("github_repository_list"), 0, "nothing to ask as");
}

/// On this machine's hub, Choose a Folder… adds a checkout here, as the first project. Create, at the sidebar's top,
/// is off until there's one to make a workspace in.
#[gpui_kit::test]
fn a_folder_here_is_added_from_the_dialog_and_add_project_stays_to_add_another(cx: &mut TestAppContext) {
    let stack = Stack::new();
    let mut ui = Ui::open(cx, &stack);
    assert!(ui.view().records().repos().is_empty());
    assert!(ui.off("create"), "with no project to make a workspace in");

    ui.click("add-project");
    ui.click("add-project-folder");
    let folder = stack.repo();
    ui.cx.simulate_path_prompt_response(move |_| Some(vec![folder]));

    ui.wait("the repository", |ui| ui.view().records().repos().len() == 1);
    assert!(!ui.has_dialog());
    assert!(ui.has("add-project"), "it's still there to add another");
    assert!(ui.on("create"), "with a project to make one in");
}

/// A world with one GitHub account, `ada`'s.
fn with_an_account() -> World {
    let mut world = World::default();
    world.github_accounts.push(github_account("g1"));
    world.observe(observed::username("g1", "ada"));
    world
}

/// A repository GitHub's account `g1` can see.
fn seen(id: &str, repository: &'static str) -> GithubRepositorySeen {
    GithubRepositorySeen {
        id: id.into(),
        repository: GithubRepositoryName::named(repository),
        private: false,
        seen_by: vec!["g1".into()],
    }
}
