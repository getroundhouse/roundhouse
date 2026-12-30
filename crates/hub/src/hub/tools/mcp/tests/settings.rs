use std::cell::Cell;
use std::time::Duration;

use protocol::client::aws::SaveAwsRole;
use protocol::client::projects::Rename;
use protocol::client::roundhouse_link::{NoCertificate, PublicAddressStanding};
use protocol::client::switches::Switch;
use protocol::fixtures::{allow_once, aws_role, deny};
use protocol::model::{ApprovalId, AwsRole};
use serde_json::{Value, json};
use tokio::time::Instant;
use tool_server_http::StandIn;

use super::support::{Server, Working, problem};
use crate::hub::tests::{aws_answering, credentials, hub_that_can_sign_for, refusal};
use crate::hub::tools::configuring::revision_of;

const ADDRESS: &str = "ada.hubs.example";

struct Settings {
    working: Working,
}

impl Settings {
    async fn new(aws: Option<&StandIn>) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let (hub, asked) = hub_that_can_sign_for(dir.path(), aws);
        Self { working: Working::on(Server::on(hub, dir), asked).await }
    }

    /// As its keeper would have it.
    fn address_is(&self, standing: PublicAddressStanding) {
        let hub = &self.working.server.hub;
        hub_public::keep_a_name(self.working.server.dir.path()).unwrap();
        hub.public_address.turn(true);
        hub.public_address.say(standing);
    }

    async fn reads(&self, tool: &str) -> Value {
        let result = self.working.calls_itself(&crate::hub::new_id(), tool, &json!({})).await;
        assert_eq!(result["isError"], false, "{result}");
        result["structuredContent"].clone()
    }

    async fn asks(&self, tool: &str, change: &Value) -> Value {
        self.working.calls_itself(&crate::hub::new_id(), tool, change).await
    }

    async fn asks_nobody(&self, tool: &str, change: &Value) -> Value {
        waiting::task::for_signal("an answer without anyone being asked", Box::pin(self.asks(tool, change))).await
    }

    fn undecided(&self) -> Vec<ApprovalId> {
        self.working.server.hub.store.open_approvals(&self.working.id).unwrap()
    }

    async fn once_asked(&self, decision: protocol::capability::approvals::Decision) {
        waiting::task::wait("the change to be asked for", || !self.undecided().is_empty()).await;
        let hub = &self.working.server.hub;
        hub.scheduler(&self.working.id).await.unwrap().decide(self.undecided().remove(0), decision).await.unwrap();
    }

    fn role(&self) -> Option<AwsRole> {
        self.working.server.hub.store.aws_role(&"second".into()).unwrap()
    }

    /// For the role there is now.
    fn asks_for_role(&self, name: &str) -> Value {
        json!({ "revision": revision_of(&self.role()), "reason": "Deploys need it.", "aws": aws_role(name) })
    }

    async fn saved_elsewhere(&self, name: &str) {
        let role = SaveAwsRole { project: "second".into(), expected: self.role(), role: Some(aws_role(name)) };
        self.working.server.hub.save_approved_aws_role(role).await.unwrap().unwrap();
    }

    async fn turn_address(&self, on: bool) {
        self.working.server.hub.set_test_switch(Switch::PublicAddress, on).await;
    }

    fn turned_on(&self) -> bool {
        *self.working.server.hub.public_address.setting().borrow()
    }
}

fn on() -> PublicAddressStanding {
    PublicAddressStanding::On { hostname: ADDRESS.into() }
}

#[tokio::test]
async fn an_agent_is_told_to_have_the_address_turned_on_then_what_aws_needs_and_nothing_once_the_role_works() {
    let aws = aws_answering(vec![refusal("AccessDenied", "Not authorized"), credentials()]).await;
    let chat = Settings::new(Some(&aws)).await;

    let first = chat.reads("get_project").await["aws"].clone();
    chat.address_is(PublicAddressStanding::Unreachable { hostname: ADDRESS.into() });
    let unreachable = chat.reads("get_project").await["aws"].clone();
    chat.address_is(on());
    let then = chat.reads("get_project").await["aws"].clone();
    chat.saved_elsewhere("Deploy").await;
    let refused = chat.reads("get_project").await["aws"].clone();
    let works = chat.reads("get_project").await["aws"].clone();

    assert!(first["next"].as_str().unwrap().contains("configure_hub"), "{first}");
    assert_eq!((&first["role"], first.get("trust"), first.get("works")), (&Value::Null, None, None));
    assert_eq!(unreachable["next"], first["next"]);
    assert_eq!(then["trust"]["provider_url"], format!("https://oidc.{ADDRESS}"));
    assert_eq!(then["trust"]["audience"], "sts.amazonaws.com");
    let condition = &then["trust"]["policy"]["Statement"][0]["Condition"]["StringEquals"];
    assert_eq!(condition[format!("oidc.{ADDRESS}:sub")], "project:second");
    assert!(then["next"].as_str().unwrap().contains("configure_project"), "{then}");
    assert_eq!(refused["works"], false);
    assert!(refused["problem"].as_str().unwrap().contains("trust policy"), "{refused}");
    assert!(refused["next"].as_str().unwrap().contains("problem"), "{refused}");
    assert_eq!((&works["works"], works.get("next")), (&json!(true), None));
    assert_eq!(works["role"], json!(aws_role("Deploy")));
}

#[tokio::test]
async fn a_role_is_saved_once_a_person_approves_it_and_the_agent_hears_whether_it_works() {
    let aws = aws_answering(vec![credentials(), refusal("AccessDenied", "Not authorized")]).await;
    let chat = Settings::new(Some(&aws)).await;
    chat.address_is(on());

    for (name, decision, works) in
        [("Deploy", deny(None), None), ("Deploy", allow_once(), Some(true)), ("Read", allow_once(), Some(false))]
    {
        let before = chat.role();
        let change = chat.asks_for_role(name);
        let decides = async {
            waiting::task::wait("the role to be asked for", || !chat.undecided().is_empty()).await;
            assert_eq!(chat.role(), before, "saved before it was approved");
            chat.once_asked(decision).await;
        };

        let (result, ()) = tokio::join!(chat.asks("configure_project", &change), decides);

        if let Some(works) = works {
            let aws = &result["structuredContent"]["aws"];
            assert_eq!((&aws["role"], &aws["works"]), (&json!(aws_role(name)), &json!(works)), "{result}");
            assert_eq!(aws["revision"], revision_of(&chat.role()));
            assert_eq!(chat.role(), Some(aws_role(name)));
        } else {
            assert!(problem(&result)["message"].as_str().unwrap().contains("declined"), "{result}");
            assert_eq!(chat.role(), before);
        }
    }
}

#[tokio::test]
async fn an_approved_change_replaces_only_what_the_person_was_shown() {
    let aws = aws_answering(vec![credentials()]).await;
    let chat = Settings::new(Some(&aws)).await;
    chat.address_is(on());
    let hub = &chat.working.server.hub;

    let change = chat.asks_for_role("Deploy");
    let renamed = async {
        waiting::task::wait("the role to be asked for", || !chat.undecided().is_empty()).await;
        let rename = Rename { project: "second".into(), name: "renamed".into() };
        hub.store.rename_project(&rename, None, || Ok(())).unwrap();
        chat.once_asked(allow_once()).await;
    };
    let (saved, ()) = tokio::join!(chat.asks("configure_project", &change), renamed);
    let change = chat.asks_for_role("Read");
    let replaced = async {
        waiting::task::wait("the role to be asked for", || !chat.undecided().is_empty()).await;
        chat.saved_elsewhere("Audit").await;
        chat.once_asked(allow_once()).await;
    };
    let (refused, ()) = tokio::join!(chat.asks("configure_project", &change), replaced);
    chat.turn_address(false).await;
    let change = json!({ "public_address": true, "revision": revision_of(&false), "reason": "AWS reads it." });
    let turned_on = async {
        waiting::task::wait("the address to be asked for", || !chat.undecided().is_empty()).await;
        chat.turn_address(true).await;
        chat.once_asked(allow_once()).await;
    };
    let (on_already, ()) = tokio::join!(chat.asks("configure_hub", &change), turned_on);

    assert_eq!(saved["isError"], false, "another setting changed: {saved}");
    for refused in [refused, on_already] {
        assert!(problem(&refused)["message"].as_str().unwrap().contains("has changed"), "{refused}");
    }
    assert_eq!((chat.role(), chat.turned_on()), (Some(aws_role("Audit")), true));
}

#[tokio::test]
async fn a_change_that_cant_be_made_is_refused_without_asking_anyone() {
    let aws = aws_answering(vec![credentials()]).await;
    let chat = Settings::new(Some(&aws)).await;
    chat.saved_elsewhere("Deploy").await;
    let image = json!({ "provider": "local", "script": "echo ready" });
    let off = revision_of(&false);

    for (tool, change, why) in [
        ("configure_project", json!({ "aws": aws_role("Read"), "image": image }), "one setting"),
        ("configure_project", json!({ "aws": null }), "one setting"),
        ("configure_project", json!({ "aws": null, "image": image }), "base images"),
        ("configure_project", json!({ "aws": { "arn": "Deploy", "region": "us-west-2" } }), "ARN"),
        ("configure_project", json!({ "reason": " " }), "reason"),
        ("configure_project", json!({ "revision": revision_of(&None::<AwsRole>) }), "has changed"),
        ("configure_hub", json!({ "aws": null }), "aws"),
        ("configure_hub", json!({}), "one setting"),
        ("configure_hub", json!({ "revision": off, "public_address": false }), "person"),
        ("configure_hub", json!({ "revision": "0", "public_address": true }), "has changed"),
        ("update_project", json!({}), "configure_project"),
    ] {
        let mut asked = chat.asks_for_role("Read");
        if tool == "configure_hub" {
            asked.as_object_mut().unwrap().remove("aws");
        }
        asked.as_object_mut().unwrap().extend(change.as_object().unwrap().clone());

        let result = chat.asks_nobody(tool, &asked).await;

        assert!(problem(&result)["message"].as_str().unwrap().contains(why), "{asked} {result}");
    }
    assert_eq!((chat.role(), chat.turned_on()), (Some(aws_role("Deploy")), false));

    let mut had_already = chat.asks_for_role("Deploy");
    had_already["revision"] = json!("from before it was saved");
    let result = chat.asks_nobody("configure_project", &had_already).await;
    assert_eq!(result["structuredContent"]["aws"]["role"], json!(aws_role("Deploy")), "{result}");
}

#[tokio::test]
async fn the_public_address_is_turned_on_once_a_person_approves_and_the_agent_hears_how_that_went() {
    let blocked = json!({ "state": "blocked", "problem": "Roundhouse blocked this hub." });
    let clock = "The clock on the hub's computer is wrong.";
    for (standing, address) in [
        (on(), json!({ "state": "on", "address": ADDRESS })),
        (PublicAddressStanding::Blocked, blocked),
        (
            PublicAddressStanding::NoCertificate { why: NoCertificate::Clock },
            json!({ "state": "no_certificate", "problem": clock }),
        ),
    ] {
        let chat = Settings::new(None).await;
        let off = chat.reads("get_hub").await["public_address"].clone();
        assert_eq!(off["state"], "off");
        let change = json!({ "public_address": true, "revision": off["revision"], "reason": "AWS reads it." });
        let answered = Cell::new(false);
        let keeps = async {
            waiting::task::wait("the address to be asked for", || !chat.undecided().is_empty()).await;
            assert!(!chat.turned_on(), "turned on before it was approved");
            chat.once_asked(allow_once()).await;
            waiting::task::wait("the address to be turned on", || chat.turned_on()).await;
            chat.address_is(PublicAddressStanding::TurningOn);
            assert_eq!(chat.reads("get_hub").await["public_address"]["state"], "turning_on");
            assert!(!answered.get(), "answered before the address was on");
            chat.address_is(standing);
        };
        let asks = async {
            let result = chat.asks("configure_hub", &change).await;
            answered.set(true);
            result
        };

        let (result, ()) = tokio::join!(asks, keeps);

        let mut read = result["structuredContent"]["public_address"].clone();
        assert_ne!(read.as_object_mut().unwrap().remove("revision").unwrap(), off["revision"]);
        assert_eq!(read, address, "{result}");
        assert_eq!(chat.reads("get_hub").await, result["structuredContent"]);
        let again = chat.asks_nobody("configure_hub", &change).await;
        assert_eq!(again["structuredContent"], result["structuredContent"]);
    }
}

#[tokio::test(start_paused = true)]
async fn the_wait_for_the_address_ends_after_three_minutes_or_when_its_told_to_answer_or_once_its_turned_off() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, _asked) = hub_that_can_sign_for(dir.path(), None);
    let waited = async |answer_within| {
        let from = Instant::now();
        hub.address_settles(from + answer_within).await;
        from.elapsed()
    };
    hub.public_address.turn(true);
    hub.public_address.say(PublicAddressStanding::TurningOn);

    assert_eq!(waited(Duration::from_hours(1)).await, Duration::from_mins(3));
    assert_eq!(waited(Duration::from_mins(1)).await, Duration::from_mins(1));
    let turned_off = async { hub.public_address.turn(false) };
    let (waited, ()) = tokio::join!(waited(Duration::from_hours(1)), turned_off);
    assert_eq!(waited, Duration::ZERO);
}

#[tokio::test]
async fn a_hub_on_its_own_relays_says_it_cant_have_a_public_address_and_asks_nobody() {
    let chat = Settings { working: Working::new().await };
    let read = chat.reads("get_hub").await["public_address"].clone();
    let change = json!({ "public_address": true, "revision": read["revision"], "reason": "AWS reads it." });

    let asked = chat.asks_nobody("configure_hub", &change).await;

    assert_eq!(read["state"], "unavailable", "{read}");
    assert_eq!(problem(&asked)["message"], read["problem"]);
    assert!(!chat.turned_on());
}
