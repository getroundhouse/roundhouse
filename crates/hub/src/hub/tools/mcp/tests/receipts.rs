use ring::digest::{SHA256, digest};
use serde_json::{Value, json};

use super::*;
use crate::store::operations::{Operation, Saved};

fn receipt(id: &str, input: &str) -> Operation {
    let digest = |json: &str| digest(&SHA256, json.as_bytes()).as_ref().try_into().unwrap();
    Operation::new(digest(id), digest(input))
}

/// A hub reads the receipts an earlier build saved, for as long as an agent's CLI may repeat the call. So neither what
/// names a receipt nor what it compares can change.
#[tokio::test]
async fn a_receipt_keeps_the_form_an_earlier_hub_saved_it_in() {
    const PROPOSED: &str = r#"{"title":"Search","context":"","questions":[{"header":"Index","text":"Where?","details":"","options":[{"label":"Hub","description":"","body":""},{"label":"Client","description":"","body":""}]}]}"#;
    let dir = tempfile::tempdir().unwrap();
    let (hub, pull_requests, _github) = crate::hub::tests::hub_on_github(dir.path()).await;
    pull_requests.set(7, github::PullRequestState::Open);
    let server = Server::on(hub, dir);
    let call = async |name, arguments: Value| {
        let call = offering_tasks("tools/call", &json!({"name":name,"arguments":arguments}));
        let answer = server.forward("unused", headers("tools/call", Some(name)), &call).await;
        assert_eq!(answer["result"]["isError"], false, "{answer}");
        answer["result"]["structuredContent"].clone()
    };
    let mut proposal = json!({"title":"Search","context":"","questions":[{"header":"Index","question":"Where?",
        "options":[{"label":"Hub","description":"","body":""},{"label":"Client","description":"","body":""}]}]});

    let made = call(proposals::PROPOSE, proposal.clone()).await;
    proposal["proposal"] = made["proposal"].clone();
    proposal["changed"] = "Dropped B.".into();
    call(proposals::REVISE, proposal).await;
    let follow = json!({"pull_requests":[7],"until":"merged","timeout_seconds":600});
    let followed = call(follows::FOLLOW, follow).await;

    let kept = &server.hub.related_records("s".into()).await.unwrap().proposals[0].id;
    let revised = format!(r#"["{kept}",{PROPOSED},"Dropped B.","toolu_1"]"#);
    let follow = r#"{"method":"start_follow","pull_requests":[7],"until":"merged","timeout_seconds":600,"call":"toolu_1","key":"toolu_1"}"#;
    let id = followed["follow_id"].as_str().unwrap();
    for (method, input, saved) in [
        ("propose", format!(r#"[{PROPOSED},"toolu_1"]"#), Saved::Proposal(kept.clone())),
        ("revise", revised, Saved::Proposal(kept.clone())),
        ("start_follow", follow.to_owned(), Saved::Follow(id.into())),
    ] {
        let operation = receipt(&format!(r#"["s","{method}",null,"toolu_1"]"#), &input);
        assert_eq!(server.hub.recorded(operation).await.unwrap(), Some(saved), "{method}");
    }
}
