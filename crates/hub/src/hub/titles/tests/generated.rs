use github::{References, Script, StandIn};
use protocol::attachment::MediaType;
use protocol::client::HubNotice;
use protocol::client::switches::Switch;
use protocol::event::titles::Outcome;
use protocol::model::TitleSource;
use protocol::prompt::Prompt;

use super::titling::{Named, png};
use crate::hub::stand_in_workers::{a_chat, first_prompt, first_reply, hub_with_stand_in_workers_reading};

#[tokio::test]
async fn both_title_settings_send_the_same_first_prompt_with_only_the_readable_issue_headline() {
    let references = References::default();
    references.set(protocol::fixtures::issue("example/project", 15, "Sign-in emails arrive too late"));
    let github = StandIn::with(Script { references: Some(references), ..Script::default() }).await;
    let prompt = "Fix https://github.com/example/project/issues/15";
    let missing = "Fix https://github.com/example/project/issues/17";
    for keep_up_to_date in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let (hub, asked) = hub_with_stand_in_workers_reading(dir.path(), &github.api(), false);
        hub.set_test_switch(Switch::KeepTitlesUpToDate, keep_up_to_date).await;
        let (made, chat) = a_chat(&hub).await;
        let named = Named { hub, asked, made, chat };
        named.answers("Sign-in email delays");
        named.prompt(&named.chat.id, Prompt::new(prompt)).await;
        named.generated(&named.chat.id).await;
        assert_eq!(named.workspace().title.as_deref(), Some("Sign-in email delays"));

        let second = named.another_chat().await;
        named.prompt(&second.id, Prompt::new(missing)).await;
        named.generated(&second.id).await;
        let [first, second] = &named.calls()[..] else { panic!("one call per first prompt") };
        let context: serde_json::Value = serde_json::from_str(&first.context).unwrap();
        let history = named.title_events();
        let [(_, event)] = history.as_slice() else { panic!("one decision for the first chat and workspace") };
        assert_eq!(event.check.outcome, Outcome::Changed);
        assert_eq!(event.turn_seq, None);
        assert!(event.workspace_named && event.issue_headline_included);
        assert!(event.input_turn_seqs.is_empty() && event.prior_summary_seq.is_none());
        assert_eq!(event.check.selection.as_ref(), Some(&first.selection));
        assert_eq!(event.context.as_ref().unwrap().responsibility.as_deref(), Some("Sign-in email delays"));
        assert_eq!(first.instructions, super::super::answers::CHAT.trim());
        assert_eq!(context["first_prompt"], prompt);
        assert_eq!(context["issue_headline"], "Sign-in emails arrive too late");
        assert_eq!(first_prompt(second).as_deref(), Some(missing));
        assert!(!second.context.contains("issue_headline"));
    }
}

#[tokio::test]
async fn a_generated_title_replaces_the_first_line_of_the_workspace_and_its_chat_from_the_prompt_and_its_images() {
    let dir = tempfile::tempdir().unwrap();
    let named = Named::new(dir.path()).await;
    named.answers("Fix the login redirect");
    let (made, chat) = (named.made.clone(), named.chat.id.clone());
    let (shot, log) = (named.add("shot.png", MediaType::Png).await, named.add("build.log", MediaType::Text).await);

    named.prompt(&chat, Prompt::carrying("fix the login\nit loops", vec![shot.id.clone(), log.id])).await;

    named.generated(&chat).await;
    let titled = named.workspace();
    assert_eq!(
        (titled.title.as_deref(), titled.title_source),
        (Some("Fix the login redirect"), TitleSource::Generated)
    );
    assert_eq!(named.chat(&chat).title.as_deref(), Some("Fix the login redirect"));
    assert_eq!((titled.name, titled.branch), (made.name, made.branch));
    let [asked] = &named.calls()[..] else { panic!("one call for both") };
    assert_eq!(
        first_prompt(asked).as_deref(),
        Some("fix the login\nit loops"),
        "the whole prompt, not only its first line"
    );
    assert_eq!(named.images(), [[(shot, png())]], "the image, and not the log");
}

#[tokio::test]
async fn switching_off_updates_keeps_the_first_title_and_summary_in_flight() {
    let dir = tempfile::tempdir().unwrap();
    let named = Named::new(dir.path()).await;
    named.hub.set_test_switch(Switch::KeepTitlesUpToDate, true).await;
    let answer = named.hold();
    named.prompt(&named.chat.id, Prompt::new("Fix the sign-in emails")).await;
    named.asked_for(1).await;

    named.hub.set_test_switch(Switch::KeepTitlesUpToDate, false).await;
    answer(first_reply("Sign-in emails"));
    named.generated(&named.chat.id).await;

    let history = named.title_events();
    let [(_, event)] = history.as_slice() else { panic!("one opening check") };
    assert!(event.workspace_named);
    assert_eq!(event.context.as_ref().unwrap().goal.as_deref(), Some("Sign-in emails"));
}

/// The generated title then goes only to the other.
#[tokio::test]
async fn a_title_typed_while_one_is_generated_stays() {
    for renaming_the_workspace in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let named = Named::new(dir.path()).await;
        let chat = named.chat.id.clone();
        let answer = named.hold();
        let mut feed = named.hub.subscribe_feed();
        let client = crate::hub::tests::chats(&named.hub);
        let mut meta = client.meta(chat.clone()).watch().await.unwrap();
        named.prompt(&chat, Prompt::new("fix the login")).await;
        named.asked_for(1).await;

        let (renamed, typed) = if renaming_the_workspace {
            named.rename_workspace("Login bug").await;
            let renamed = named.workspace();
            ((renamed.title, renamed.title_source), "Login bug")
        } else {
            named.rename_chat("fix the login").await;
            let renamed = named.chat(&chat);
            ((renamed.title, renamed.title_source), "fix the login")
        };
        answer(first_reply("Fix the login redirect"));

        assert_eq!((renamed.0.as_deref(), renamed.1), (Some(typed), TitleSource::ByHand), "{renaming_the_workspace}");
        if renaming_the_workspace {
            crate::hub::tests::until_chat(&mut meta, |chat| chat.title.as_deref() == Some("Fix the login redirect"))
                .await;
        } else {
            waiting::task::for_signal("the generated workspace title", async {
                loop {
                    let notice = feed.recv().await.unwrap();
                    if matches!(&*notice, HubNotice::Workspace(w) if w.title_source==TitleSource::Generated) {
                        break;
                    }
                }
            })
            .await;
        }
        let history = named.title_events();
        let [(_, event)] = history.as_slice() else { panic!("one opening check") };
        assert_eq!(event.workspace_named, !renaming_the_workspace);
        assert_eq!(event.context.is_some(), renaming_the_workspace);
        let (workspace, chat) = (named.workspace(), named.chat(&chat));
        let [kept, generated] = if renaming_the_workspace {
            [(workspace.title, workspace.title_source), (chat.title, chat.title_source)]
        } else {
            [(chat.title, chat.title_source), (workspace.title, workspace.title_source)]
        };
        assert_eq!((kept.0.as_deref(), kept.1), (Some(typed), TitleSource::ByHand), "{renaming_the_workspace}");
        assert_eq!((generated.0.as_deref(), generated.1), (Some("Fix the login redirect"), TitleSource::Generated));
    }
}

#[tokio::test]
async fn a_prompt_of_only_an_image_is_titled_once_its_generated_title_comes() {
    let dir = tempfile::tempdir().unwrap();
    let named = Named::new(dir.path()).await;
    let chat = named.chat.id.clone();
    let answer = named.hold();
    let shot = named.add("shot.png", MediaType::Png).await;

    named.prompt(&chat, Prompt::carrying("", vec![shot.id.clone()])).await;

    named.asked_for(1).await;
    assert!(named.workspace().title.is_none() && named.chat(&chat).title.is_none());
    answer(first_reply("Fix the queue error"));
    named.generated(&chat).await;
    let titled = named.workspace();
    assert_eq!((titled.title.as_deref(), titled.title_source), (Some("Fix the queue error"), TitleSource::Generated));
    assert_eq!(named.chat(&chat).title.as_deref(), Some("Fix the queue error"));
    assert_eq!(named.calls().len(), 1, "one call for both");
    assert_eq!(named.images(), [[(shot, png())]]);
}
