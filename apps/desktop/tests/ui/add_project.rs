//! `pairing.rs` has the dialog on a remote hub.

use client_core::add_project::SEARCH_PAUSE;
use client_core::fake_hub::{RepositoriesSaid, World};
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, ScrollDelta, TestAppContext, point, px};
use protocol::client::github_repositories::GithubRepositorySeen;
use protocol::fixtures::{github_account, observed};
use protocol::model::{GithubRepositoryName, Observation, Observed, Rev};

use crate::support::{FakeHub, Stack, Ui};

/// Picking it again closes the dialog on the project already there.
#[spec_link::spec("sidebar/add-project.md", "add-or-return-adds-the-repository-picked-or-the-address-typed")]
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

#[spec_link::spec(
    "sidebar/add-project.md",
    "add-project-at-the-right-end-of-the-sidebar-s-heading-opens-the-same-dialog-whichever-hub-the-window-shows"
)]
#[spec_link::spec(
    "sidebar/add-project.md",
    "typing-in-the-search-narrows-the-list-to-the-repositories-with-what-s-typed-in-their-owner-or-name"
)]
#[spec_link::spec("sidebar/add-project.md", "down-and-up-in-the-search-move-the-pick-through-the-list-a-row-at-a-time")]
#[spec_link::spec("sidebar/add-project.md", "add-or-return-adds-the-repository-picked-or-the-address-typed")]
#[gpui_kit::test]
fn down_in_the_search_picks_what_it_found_and_return_adds_it(cx: &mut TestAppContext) {
    let stack = Stack::new();
    let github = stack.start_hub_listing_stand_in_github();
    github.repositories.set("R_notes", "ada/notes");
    github.repositories.set("R_signals", "ada/signals");
    let mut ui = Ui::open(cx, &stack);
    ui.click("add-project");
    ui.wait("the repositories ada can see", |ui| ui.has("github-repository-R_notes"));

    // Typed into the search as the dialog opened, in capitals, which the hub matches all the same.
    ui.input("SIG");
    ui.cx.executor().advance_clock(SEARCH_PAUSE);
    ui.wait("what the search finds", |ui| !ui.has("github-repository-R_notes"));
    ui.press("down");
    ui.press("enter");
    ui.wait("the dialog to close once it's added", |ui| !ui.has_dialog());
    ui.wait("the project in the records", |ui| !ui.view().records().repos().is_empty());

    let names: Vec<String> = ui.view().records().repos().iter().map(|repo| repo.name.clone()).collect();
    assert_eq!(names, ["signals"]);
}

#[spec_link::spec(
    "sidebar/add-project.md",
    "typing-in-the-search-narrows-the-list-to-the-repositories-with-what-s-typed-in-their-owner-or-name"
)]
#[gpui_kit::test]
fn a_search_finds_the_repositories_of_the_owner_typed(cx: &mut TestAppContext) {
    let stack = Stack::new();
    let github = stack.start_hub_listing_stand_in_github();
    github.repositories.set("R_notes", "ada/notes");
    github.repositories.set("R_ledger", "northwind/ledger");
    let mut ui = Ui::open(cx, &stack);
    ui.click("add-project");
    ui.wait("the repositories ada can see", |ui| ui.has("github-repository-R_notes"));

    ui.input("north");
    ui.cx.executor().advance_clock(SEARCH_PAUSE);
    ui.wait("what the search finds", |ui| !ui.has("github-repository-R_notes"));

    assert!(ui.has("github-repository-R_ledger"), "found by its owner");
}

#[spec_link::spec("sidebar/add-project.md", "a-long-list-is-read-a-page-at-a-time")]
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

#[spec_link::spec("sidebar/add-project.md", "when-adding-fails-the-dialog-says-why-under-the-address-and-stays-open")]
#[spec_link::spec("sidebar/add-project.md", "the-list-says-why-it-has-no-repositories-to-show")]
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
    assert!(ui.bounds("add-project-failure").top() >= ui.bounds("add-project-address").bottom(), "under the address");
}

#[spec_link::spec(
    "sidebar/add-project.md",
    "typing-in-the-search-narrows-the-list-to-the-repositories-with-what-s-typed-in-their-owner-or-name"
)]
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
    let kept = ui.has("github-repository-R_notes");
    ui.cx.executor().advance_clock(SEARCH_PAUSE);
    ui.wait("what the search finds", |ui| !ui.has("github-repository-R_notes"));

    assert_eq!(while_typing, 1, "only the list as it opened");
    assert!(kept, "the list keeps what it showed until the hub answers");
    assert_eq!(asked.count("github_repository_list"), 2);
    let last = asked.last("github_repository_list").unwrap();
    assert_eq!(last["search"], "sig");
    assert!(ui.has("github-repository-R_signals"));
}

#[spec_link::spec("sidebar/add-project.md", "each-repository-s-row-names-it-and-the-accounts-that-can-see-it")]
#[gpui_kit::test]
fn an_account_named_while_the_dialog_is_open_is_named_in_its_rows(cx: &mut TestAppContext) {
    let mut world = World::default();
    world.github_accounts.push(github_account("g1"));
    let vault = GithubRepositorySeen { private: true, ..seen("R_vault", "northwind/vault") };
    world.github_says.repositories = RepositoriesSaid::Listed(vec![seen("R_ledger", "northwind/ledger"), vault]);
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
    assert_eq!(ui.labelled("northwind/ledger, ada").len(), 1, "{}", ui.texts_shown());
    assert_eq!(ui.labelled("northwind/vault, Private · ada").len(), 1, "{}", ui.texts_shown());
}

#[spec_link::spec("sidebar/add-project.md", "with-no-github-account-connected-the-list-says-so-with-open-settings")]
#[gpui_kit::test]
fn with_no_github_account_it_offers_to_connect_one(cx: &mut TestAppContext) {
    let world = World::default();
    let asked = world.asked.clone();
    let fake = FakeHub::holding(world);
    let mut ui = Ui::open_on(cx, &fake);

    ui.click("add-project");
    ui.wait("why there's no list", |ui| ui.has("add-project-no-account"));
    assert!(ui.off("add-project-confirm"), "nothing to add yet");
    ui.click("add-project-address");
    ui.input("https://gitlab.com/ada/elsewhere.git");
    assert!(ui.on("add-project-confirm"), "an address can still be added");
    ui.click("add-project-connect");
    ui.wait("Settings", |ui| ui.has("settings-page-git"));

    assert!(!ui.has_dialog());
    assert_eq!(asked.count("github_repository_list"), 0, "nothing to ask as");
}

/// Create, at the sidebar's top, is off until there's one to make a workspace in.
#[spec_link::spec(
    "sidebar/add-project.md",
    "on-this-mac-s-hub-choose-a-folder-adds-a-project-from-a-folder-on-this-mac-that-holds-a-clone-of-its-repository"
)]
#[spec_link::spec("sidebar.md", "create-opens-the-new-workspace-dialog-for-the-selected-workspace-s-project")]
#[spec_link::spec("sidebar.md", "add-project-is-written-out-in-words-at-the-right-end-of-the-heading")]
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

fn with_an_account() -> World {
    let mut world = World::default();
    world.github_accounts.push(github_account("g1"));
    world.observe(observed::username("g1", "ada"));
    world
}

fn seen(id: &str, repository: &'static str) -> GithubRepositorySeen {
    GithubRepositorySeen {
        id: id.into(),
        repository: GithubRepositoryName::named(repository),
        private: false,
        seen_by: vec!["g1".into()],
    }
}

#[spec_link::spec(
    "sidebar/add-project.md",
    "typing-in-the-search-narrows-the-list-to-the-repositories-with-what-s-typed-in-their-owner-or-name"
)]
#[gpui_kit::test]
fn with_nothing_matching_the_search_the_list_says_so_naming_it(cx: &mut TestAppContext) {
    let mut world = with_an_account();
    world.github_says.repositories = RepositoriesSaid::Listed(vec![seen("R_notes", "ada/notes")]);
    let fake = FakeHub::holding(world);
    let mut ui = Ui::open_on(cx, &fake);
    ui.click("add-project");
    ui.wait("every repository", |ui| ui.has("github-repository-R_notes"));

    ui.input("timber");
    ui.cx.executor().advance_clock(SEARCH_PAUSE);
    ui.wait("nothing to list", |ui| ui.has("add-project-none"));

    assert!(!ui.has("github-repository-R_notes"));
}

#[spec_link::spec("sidebar/add-project.md", "the-list-says-why-it-has-no-repositories-to-show")]
#[gpui_kit::test]
fn while_the_list_is_first_read_it_says_so(cx: &mut TestAppContext) {
    let mut world = with_an_account();
    world.github_says.repositories = RepositoriesSaid::Reading;
    let fake = FakeHub::holding(world);
    let mut ui = Ui::open_on(cx, &fake);

    ui.click("add-project");
    ui.wait("the list being read", |ui| ui.has("add-project-reading"));

    assert!(!ui.has("add-project-no-account") && !ui.has("add-project-unlisted"));
}

fn picked(ui: &mut Ui<'_>, at: usize) -> bool {
    let id = gpui_kit::ElementId::Name(format!("github-repository-R_{at:02}").into());
    ui.frame();
    ui.cx.update_window(ui.handle, |_, window, _| window.try_find(id).and_then(|row| row.selected())).unwrap()
        == Some(true)
}

#[spec_link::spec("sidebar/add-project.md", "down-and-up-in-the-search-move-the-pick-through-the-list-a-row-at-a-time")]
#[gpui_kit::test]
fn down_and_up_move_the_pick_a_row_at_a_time_and_the_list_keeps_it_in_sight(cx: &mut TestAppContext) {
    let mut world = with_an_account();
    let listed = (0..40).map(|at| seen(&format!("R_{at:02}"), "ada/notes")).collect();
    world.github_says.repositories = RepositoriesSaid::Listed(listed);
    let asked = world.asked.clone();
    let fake = FakeHub::holding(world);
    let mut ui = Ui::open_on(cx, &fake);
    ui.click("add-project");
    ui.wait("the list", |ui| ui.has("github-repository-R_00"));
    ui.press("up");
    assert!(!picked(&mut ui, 0), "Up with nothing picked picks nothing");

    for _ in 0..30 {
        ui.press("down");
    }
    let at_29 = (picked(&mut ui, 29), ui.visible("github-repository-R_29"));
    ui.press("up");
    let at_28 = picked(&mut ui, 28);
    for _ in 0..30 {
        ui.press("up");
    }
    let at_first = picked(&mut ui, 0);
    ui.input("x");
    ui.cx.executor().advance_clock(SEARCH_PAUSE);
    ui.wait("the search", |_| asked.count("github_repository_list") == 2);

    assert_eq!(at_29, (true, true), "the thirtieth row, scrolled into sight");
    assert!(at_28, "and back a row");
    assert!(at_first, "the pick stops at the first row");
    assert_eq!(asked.last("github_repository_list").unwrap()["search"], "x", "typing still goes into the search");
}
