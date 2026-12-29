//! `pairing.rs` has the dialog on a remote hub.

use client_core::add_project::SEARCH_PAUSE;
use gpui_kit::{AppContext as _, ScrollDelta, TestAppContext, point, px};
use protocol::client::github_repositories::GithubRepositoryList;
use protocol::client::providers::ProvidersClient;
use protocol::fixtures::{github_account, observed};
use test_hub::{GithubRepositories, GithubScript, TestHub};

use crate::support::{Ui, direct_source};

#[gpui_kit::test]
fn a_named_project_takes_both_repositories_and_another_can_use_one_of_them(cx: &mut TestAppContext) {
    let repos = GithubRepositories::default();
    repos.set("R_notes", "ada/notes");
    repos.set("R_signals", "ada/signals");
    let hub = with_an_account(repos);
    let mut ui = Ui::open_on(cx, &hub);
    ui.pick_item("sidebar-add", "Add project");
    ui.wait("both repositories", |ui| ui.has("github-repository-R_signals"));
    ui.click("add-project-name");
    ui.input("Site");
    ui.click("github-repository-R_signals");
    ui.click("github-repository-R_notes");
    ui.click("add-project-confirm");
    ui.wait("the project and both repositories", |ui| {
        !ui.has_dialog()
            && ui.view().records().projects().len() == 1
            && ui.view().records().all_repositories().len() == 2
    });
    let site = ui.view().records().projects()[0].clone();
    assert_eq!(site.name, "Site");
    assert_eq!(ui.view().records().repositories(&site.id).count(), 2);
    ui.pick_item("sidebar-add", "Add project");
    ui.wait("the same repository offered", |ui| ui.has("github-repository-R_signals"));
    ui.click("github-repository-R_signals");
    ui.click("add-project-confirm");
    ui.wait("a second project", |ui| ui.view().records().projects().len() == 2);
    let view = ui.view();
    let records = view.records();
    assert_eq!(records.all_repositories().len(), 3);
    assert!(records.projects().iter().any(|p| p.name == "signals"));
}

#[gpui_kit::test]
fn down_in_the_search_picks_what_it_found_and_return_adds_it(cx: &mut TestAppContext) {
    let repos = GithubRepositories::default();
    repos.set("R_notes", "ada/notes");
    repos.set("R_signals", "ada/signals");
    let hub = with_an_account(repos);
    let mut ui = Ui::open_on(cx, &hub);
    ui.pick_item("sidebar-add", "Add project");
    ui.wait("the repositories ada can see", |ui| ui.has("github-repository-R_notes"));

    ui.input("sig");
    ui.cx.executor().advance_clock(SEARCH_PAUSE);
    ui.wait("what the search finds", |ui| !ui.has("github-repository-R_notes"));
    ui.press("down");
    ui.press("enter");
    ui.wait("the dialog to close once it's added", |ui| !ui.has_dialog());
    ui.wait("the project in the records", |ui| !ui.view().records().projects().is_empty());

    let names: Vec<String> = ui.view().records().projects().iter().map(|repo| repo.name.clone()).collect();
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
    ui.pick_item("sidebar-add", "Add project");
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

    ui.pick_item("sidebar-add", "Add project");
    ui.wait("why there's no list", |ui| ui.has("add-project-unlisted"));
    repos.fail(false);
    ui.click("add-project-try-again");
    ui.wait("the list", |ui| ui.has("github-repository-R_notes"));
    repos.hide("R_notes", true);
    ui.click("github-repository-R_notes");
    ui.click("add-project-confirm");
    ui.wait("why it wasn't added", |ui| ui.has("add-project-failure"));

    assert!(ui.has_dialog());
    assert!(ui.view().records().projects().is_empty());
    assert!(ui.on("add-project-confirm"), "it can be tried again");
}

#[gpui_kit::test]
fn a_lost_reply_leaves_the_project_visible_and_trying_again_never_adds_a_second_copy(cx: &mut TestAppContext) {
    let repos = GithubRepositories::default();
    repos.set("R_notes", "ada/notes");
    let hub = with_an_account(repos);
    hub.wire().disconnect_after_next_seven("Projects.add");
    let mut ui = Ui::open_on(cx, &hub);
    ui.pick_item("sidebar-add", "Add project");
    ui.wait("the repository", |ui| ui.has("github-repository-R_notes"));
    ui.click("github-repository-R_notes");
    ui.click("add-project-confirm");

    ui.wait("the saved project and missing reply", |ui| {
        ui.view().records().projects().len() == 1 && ui.has("add-project-failure")
    });
    assert_eq!(
        ui.label("add-project-failure").as_deref(),
        Some("Tried to add the project, but the hub didn't respond.")
    );
    assert_eq!(hub.asked().count("Projects.add"), 1);

    ui.click("add-project-confirm");
    ui.wait("the same project confirmed", |ui| !ui.has_dialog());
    assert_eq!(hub.asked().count("Projects.add"), 2);
    assert_eq!(hub.projects().len(), 1);
}

#[gpui_kit::test]
fn a_search_is_asked_once_typing_pauses(cx: &mut TestAppContext) {
    let repos = GithubRepositories::default();
    repos.set("R_notes", "ada/notes");
    repos.set("R_signals", "ada/signals");
    let hub = with_an_account(repos);
    let asked = hub.asked();
    let mut ui = Ui::open_on(cx, &hub);
    ui.pick_item("sidebar-add", "Add project");
    ui.wait("every repository", |ui| ui.has("github-repository-R_notes"));

    for key in ["s", "i", "g"] {
        ui.input(key);
        ui.frame();
    }
    let while_typing = asked.count("Projects.github_repositories");
    ui.cx.executor().advance_clock(SEARCH_PAUSE);
    ui.wait("what the search finds", |ui| !ui.has("github-repository-R_notes"));

    assert_eq!(while_typing, 1, "only the list as it opened");
    assert_eq!(asked.count("Projects.github_repositories"), 2);
    let (last,): (GithubRepositoryList,) = asked.last_input("Projects.github_repositories").unwrap();
    assert_eq!(last.search, "sig");
    assert!(ui.has("github-repository-R_signals"));
}

#[gpui_kit::test]
fn the_current_selection_stays_above_the_next_search(cx: &mut TestAppContext) {
    let repos = GithubRepositories::default();
    repos.set("R_notes", "ada/notes");
    repos.set("R_signals", "ada/signals");
    let hub = with_an_account(repos);
    let mut ui = Ui::open_on(cx, &hub);
    ui.pick_item("sidebar-add", "Add project");
    ui.wait("notes", |ui| ui.has("github-repository-R_notes"));
    ui.click("github-repository-R_notes");
    ui.click("add-project-search");
    ui.input("sig");
    ui.cx.executor().advance_clock(SEARCH_PAUSE);
    ui.wait("the new search", |ui| ui.has("github-repository-R_signals"));
    assert!(ui.has("github-repository-R_notes"));
    ui.click("github-repository-R_notes");
    ui.wait("the unchecked repository no longer matches", |ui| !ui.has("github-repository-R_notes"));
    assert!(ui.off("add-project-confirm"));
}

#[gpui_kit::test]
fn with_no_github_account_it_offers_to_connect_one(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let asked = hub.asked();
    let mut ui = Ui::open_on(cx, &hub);

    ui.pick_item("sidebar-add", "Add project");
    ui.wait("why there's no list", |ui| ui.has("add-project-no-account"));
    ui.click("add-project-connect");
    ui.wait("Settings", |ui| ui.has("settings-page-git"));

    assert!(!ui.has_dialog());
    assert_eq!(asked.count("Projects.github_repositories"), 0, "nothing to ask as");
}

#[gpui_kit::test]
fn opening_git_from_add_project_changes_the_page_when_settings_is_already_open(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let mut ui = Ui::open_on(cx, &hub);
    crate::settings::open_settings(&mut ui);
    ui.cx
        .update_window(ui.handle, |_, window, cx| {
            ui.view.update(cx, |view, cx| view.add_repository(window, cx));
        })
        .unwrap();
    ui.wait("the connect button", |ui| ui.has("add-project-connect"));
    ui.click("add-project-connect");
    ui.wait("Git in Settings", |ui| ui.has("git-connect"));
    assert!(!ui.has_dialog());
}

#[gpui_kit::test]
fn a_folder_warns_as_a_provider_declares_a_separate_filesystem_while_the_dialog_is_open(cx: &mut TestAppContext) {
    use protocol::client::machines::{ChangeProvider, ProviderChange};
    use protocol::model::{Observation, Observed, Rev};

    let hub = TestHub::new();
    let replacement = TestHub::new();
    let client = replacement.connect("editor").unwrap();
    let remote = client.records().unwrap().providers.into_iter().find(|p| p.name.as_str() == "remote").unwrap();
    for source in [&hub, &replacement] {
        source.wire().omit_provider_records();
        source.observe(Observation::ProviderDeclared {
            name: remote.name.clone(),
            declaration: Observed::NotKnown,
            rev: Rev::default(),
        });
    }
    let first = hub.connector_with_seven();
    let next = replacement.connector_with_seven();
    let (_dir, source) = crate::support::direct_source(&hub);
    let mut ui = Ui::open_on_source(cx, source.with_direct(move |intro| first(intro).or_else(|_| next(intro))));
    assert_eq!(hub.hub().provider_readers(), 0);
    let folder = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(folder.path().join(".git")).unwrap();
    let path = folder.path().to_path_buf();
    ui.pick_item("sidebar-add", "Add project");
    ui.click("add-project-folder");
    ui.cx.simulate_path_prompt_response(move |_| Some(vec![path]));
    ui.wait("the checked folder and the watch", |ui| {
        ui.has("project-folder-0") && ui.on("add-project-confirm") && hub.hub().provider_readers() == 1
    });
    let list = client_core::ListWatch::new(ui.view().hub().client::<ProvidersClient>().configurations());
    let undeclared = || {
        list.current().unwrap().is_some_and(|l| {
            l.fresh && l.value.get(&remote.name).is_some() && !l.value.display.contains_key(&remote.name)
        })
    };
    ui.wait("the initial list before the declaration", |_| undeclared());
    let warning = |ui: &mut Ui<'_>| folder_warning(ui, folder.path());
    assert_eq!(warning(&mut ui), Some(false));
    hub.observe(observed::managed_provider("remote"));
    ui.wait("the warning on the folder", |ui| warning(ui) == Some(true));
    assert!(ui.view().records().providers().is_empty());

    drop(hub);
    ui.wait("the same scope relists without the old declaration", |ui| {
        replacement.hub().provider_readers() == 1 && undeclared() && warning(ui) == Some(false)
    });
    drop(list);
    replacement.observe(observed::managed_provider("remote"));
    ui.wait("the replacement declares a separate filesystem", |ui| warning(ui) == Some(true));
    client
        .call(ChangeProvider { name: remote.name, expected: Some(remote.rev), change: ProviderChange::Remove })
        .unwrap();
    ui.wait("removing the provider clears the warning", |ui| warning(ui) == Some(false));
    ui.click("cancel-add-project");
    ui.wait("the last reader to leave", |_| replacement.hub().provider_readers() == 0);
}

fn folder_warning(ui: &mut Ui<'_>, folder: &std::path::Path) -> Option<bool> {
    // An open tooltip keeps its original words.
    ui.hover("add-project-search");
    ui.wait_out_a_tooltip();
    ui.hover("project-folder-0");
    ui.wait_out_a_tooltip();
    ui.label("tooltip-words")
        .filter(|text| text.contains(folder.file_name().unwrap().to_str().unwrap()))
        .map(|text| text.contains("no remote address") && text.contains("Every workspace in this project"))
}

/// Create, at the sidebar's top, is off until there's one to make a workspace in.
#[gpui_kit::test]
fn a_folder_here_is_added_from_the_dialog_and_add_project_stays_to_add_another(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let folder = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(folder.path().join(".git")).unwrap();
    let path = folder.path().to_path_buf();
    let mut ui = Ui::open_on(cx, &hub);
    assert!(ui.view().records().projects().is_empty());
    assert!(ui.off("create"), "with no project to make a workspace in");
    let preview = hub.wire().hold_seven_requests("Projects.check_folder");

    ui.pick_item("sidebar-add", "Add project");
    ui.click("add-project-folder");
    ui.cx.simulate_path_prompt_response(move |_| Some(vec![path]));

    ui.wait("the folder under inspection", |ui| ui.has("project-folder-0") && preview.held() == 1);
    assert!(ui.off("add-project-confirm"));
    ui.click("project-folder-0");
    ui.wait("the cross on the folder", |ui| ui.has("remove-folder-0"));
    ui.click("remove-folder-0");
    assert!(!ui.has("project-folder-0"));
    preview.let_go();
    ui.click("add-project-folder");
    let path = folder.path().to_path_buf();
    ui.cx.simulate_path_prompt_response(move |_| Some(vec![path]));
    ui.wait("the folder checked again", |ui| ui.has("project-folder-0") && ui.on("add-project-confirm"));
    assert!(ui.view().records().projects().is_empty());
    ui.click("add-project-confirm");
    ui.wait("the project and the add reply", |ui| ui.view().records().projects().len() == 1 && !ui.has_dialog());
    assert!(ui.has("sidebar-add"), "it's still there to add another");
    assert!(ui.on("create"), "with a project to make one in");
}

#[gpui_kit::test]
fn settings_adds_a_namesake_and_the_workspace_picker_qualifies_both(cx: &mut TestAppContext) {
    let repos = GithubRepositories::default();
    repos.set("R_signals", "ada/signals");
    repos.set("R_other", "example/signals");
    let hub = with_an_account(repos);
    let (_dir, source) = direct_source(&hub);
    let mut ui = Ui::open_on_source(cx, source.with_direct(hub.connector_with_seven()));
    ui.pick_item("sidebar-add", "Add project");
    ui.wait("the repository", |ui| ui.has("github-repository-R_signals"));
    ui.click("github-repository-R_signals");
    ui.click("add-project-confirm");
    ui.wait("one project", |ui| !ui.has_dialog() && ui.view().records().projects().len() == 1);
    let id = ui.first_project_id();
    ui.open_new_workspace();
    assert!(!ui.has("new-workspace-repository"));
    ui.press("escape");

    crate::settings::open_settings(&mut ui);
    ui.click(format!("settings-page-project-{id}"));
    ui.click("project-name");
    ui.press("secondary-a");
    ui.input("Draft");
    assert!(ui.has("project-github"));
    assert!(!ui.has("project-manage-repositories"));
    ui.click("project-repositories");
    assert!(!ui.has("project-name") && !ui.has("project-github"));
    ui.click("project-manage-repositories");
    ui.wait("the repository dialog", Ui::has_dialog);
    ui.press("escape");
    assert_ne!(ui.view().records().projects()[0].name, "Draft", "leaving the field does not rename a project");
    ui.click("project-general");
    ui.click("project-name");
    ui.press("secondary-a");
    ui.input("Site");
    ui.press("enter");
    ui.wait("the new name", |ui| ui.view().records().projects()[0].name == "Site");
    ui.click("project-repositories");
    ui.click("project-manage-repositories");
    ui.wait("the second repository", |ui| ui.has("github-repository-R_other"));
    assert!(!ui.has("github-repository-R_signals"));
    ui.click("github-repository-R_other");
    ui.click("add-project-confirm");
    ui.wait("both repositories", |ui| !ui.has_dialog() && ui.view().records().repositories(&id).count() == 2);
    ui.press("escape");
    ui.open_new_workspace();
    ui.click("new-workspace-repository");
    ui.click_menu_item("example/signals");
    ui.click("new-workspace-empty");
    let made = ui.wait_for_a_new_workspace(0);
    let view = ui.view();
    let snapshot = view.records();
    let workspace = snapshot.workspaces().iter().find(|w| w.id == made).unwrap();
    let labels =
        snapshot.repositories(&id).map(|r| snapshot.repository_label(r)).collect::<std::collections::BTreeSet<_>>();
    assert_eq!(labels, ["ada/signals", "example/signals"].into());
    let chosen = snapshot.repositories(&id).find(|r| r.name == "example-signals").unwrap().id.clone();
    assert_eq!(workspace.repository_id.as_ref(), Some(&chosen));
    ui.wait("the repository kept for the next workspace", |ui| {
        ui.view().records().new_workspace_draft().is_some_and(|draft| draft.repository_id.as_ref() == Some(&chosen))
    });
    ui.open_new_workspace();
    assert!(ui.shows_label("new-workspace-repository", "Repository · example/signals"));
}

pub(super) fn with_an_account(repositories: GithubRepositories) -> TestHub {
    repositories.viewer("tok-g1", "ada");
    let hub = TestHub::builder()
        .github_script(GithubScript { repositories: Some(repositories), ..Default::default() })
        .build();
    hub.github().add_account_with_token(&github_account("g1"), "tok-g1");
    hub.observe(observed::username("g1", "ada"));
    hub
}
