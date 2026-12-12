use protocol::client::HubNotice;
use protocol::frame;
use protocol::model::StartedBy;

use crate::keeps_its_form;

const WORKSPACE: &str = r#"{"notice":"workspace","id":"w","repo_id":"r","name":"n","branch":"n","base_ref":null,"path":"/w/n","status":"ready","provider":"local","instance_id":"w","created_at_ms":1,"archived_at_ms":null,"setup":{"state":"succeeded"},"port_base":55000,"rev":2"#;
const SESSION: &str = r#"{"notice":"session","id":"s","workspace_id":"w","agent":"claude","model":"opus","mode":{"unasked":"everything","beyond":"asks"},"effort":"high","status":"idle","last_seq":4,"created_at_ms":1,"updated_at_ms":2,"open_approvals":[],"rev":3"#;

/// A workspace or a chat from a hub that didn't say is the person's, and the person's is sent without it, so an older
/// client reads the same. One a newer hub's starter started isn't the person's.
#[test]
fn who_started_a_workspace_or_a_chat_keeps_its_form() {
    let by_a_chat = StartedBy::Session { session_id: "s-split".into(), call: Some("toolu_1".into()) };
    keeps_its_form(&by_a_chat, r#"{"by":"session","session_id":"s-split","call":"toolu_1"}"#);
    keeps_its_form(&StartedBy::Session { session_id: "s".into(), call: None }, r#"{"by":"session","session_id":"s"}"#);
    for record in [WORKSPACE, SESSION] {
        let read = |more: &str| {
            let notice: HubNotice = frame::decode(format!("{record}{more}}}").as_bytes()).unwrap();
            let written = String::from_utf8(frame::encode(&notice).unwrap()).unwrap();
            let started_by = match notice {
                HubNotice::Workspace(workspace) => workspace.started_by,
                HubNotice::Session(session) => session.started_by,
                other => panic!("{other:?}"),
            };
            (started_by, written.contains(r#""started_by""#))
        };

        assert_eq!(read(""), (StartedBy::Person, false), "{record}");
        let started = r#","started_by":{"by":"session","session_id":"s-split","call":"toolu_1"}"#;
        assert_eq!(read(started), (by_a_chat.clone(), true), "{record}");
        assert_eq!(read(r#","started_by":{"by":"a_schedule","at":9}"#).0, StartedBy::Unknown, "{record}");
    }
}
