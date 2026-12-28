use protocol::capability::calls::output::McpContent;
use protocol::capability::calls::{Call, CallOutput};
use protocol::client::reader::{Body, Command, CommandState, Document};
use protocol::client::window::Window;
use protocol::event::{CommandEnd, EventBody};
use protocol::fixtures::{typed_call, typed_result};
use protocol::model::{Seq, SessionId};
use rusqlite::params;
use serde_json::{Value, json};

use super::super::before::BEFORE_RECORDED_COMMANDS;
use super::super::{migrate_to, open_connection};
use crate::store::events::backfill::rebuild;
use crate::store::{Store, StoreError};

fn call(id: &str, tool: &str) -> EventBody {
    let call = Call::Mcp { server: "roundhouse".into(), tool: tool.into(), input: json!({ "command": "make" }) };
    let blocks = vec![typed_call(id, call)];
    EventBody::Assistant { message_id: None, subagent: None, model: None, blocks, first_index: None }
}

fn answer(call: &str, command: &str, state: &str, more: &Value) -> EventBody {
    let mut told = json!({
        "command_id": command, "computer": { "id": "mini", "name": "Mac mini" }, "command": "make",
        "folder": "/Users/ada", "state": state, "message": "",
    });
    told.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    let content = vec![McpContent::Text { text: told.to_string() }];
    let output = CallOutput::Mcp { content, summary: None, structured: None };
    EventBody::AgentUser { subagent: None, blocks: vec![typed_result(call, output, false)] }
}

#[test]
fn an_upgrade_records_the_commands_that_agents_calls_told_of() -> Result<(), StoreError> {
    let bodies = [
        call("a", "run_on_computer"),
        answer("a", "quick", "finished", &json!({ "exit_code": 0, "stdout": "Xcode 26.1\n" })),
        call("b", "run_on_computer"),
        answer("b", "slow", "waiting_for_person", &json!({})),
        call("c", "get_computer_command"),
        answer("c", "slow", "didnt_run", &json!({ "code": "declined" })),
        call("d", "run_on_computer"),
    ];
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("hub.db");
    let chat = SessionId::from("s");
    {
        let mut db = open_connection(&path)?;
        migrate_to(&mut db, None, BEFORE_RECORDED_COMMANDS)?;
        db.execute_batch(
            "INSERT INTO projects (id,name,created_at_ms) VALUES ('p','site',0);
             INSERT INTO repositories (id,project_id,position,name,path) VALUES ('r','p',0,'web','/web');
             INSERT INTO workspaces (id,project_id,repository_id,name,branch,status,provider,instance_id,created_at_ms)
                 VALUES ('w','p','r','ash','ash','ready','local','w',0);
             INSERT INTO chats (id,workspace_id,status,created_at_ms,updated_at_ms,last_seq)
                 VALUES ('s','w','idle',0,1800000000000,7);
             INSERT INTO chat_execution (chat_id,agent) VALUES ('s','claude');",
        )?;
        let tx = db.transaction()?;
        for (seq, body) in (1..).zip(&bodies) {
            tx.execute(
                "INSERT INTO events(session_id,seq,place,kind,body,ts_ms) VALUES ('s',?1,?1,?2,?3,1800000000000)",
                params![seq, body.kind(), serde_json::to_string(body)?],
            )?;
        }
        rebuild(&tx, &chat)?;
        tx.commit()?;
    }

    let store = Store::open(&path, &dir.path().join("backups"))?;

    let doc = Document { chat, child: None };
    let items = store.subscription_batch(&doc, Window::LATEST, Seq::default(), None).unwrap().items;
    let commands: Vec<(u64, &Command)> = items
        .iter()
        .filter_map(|item| {
            if let Body::Command(command) = &item.body { Some((item.order.id.seq.get(), &**command)) } else { None }
        })
        .collect();
    let [(1, quick), (4, slow)] = commands.as_slice() else { panic!("{items:?}") };
    let ended = |command: &Command| {
        let CommandState::Ended(ended) = &command.state else { panic!("{command:?}") };
        (ended.end.clone(), ended.quoted.clone())
    };
    assert_eq!((quick.on.name.as_str(), quick.command.as_str()), ("Mac mini", "make"));
    assert_eq!(ended(quick), (CommandEnd::Exited { status: 0 }, Some("Xcode 26.1".into())));
    let declined = CommandEnd::Refused { refusal: protocol::computer::Refusal::Declined };
    assert_eq!(ended(slow), (declined, None));
    let left: Vec<u64> =
        items.iter().filter(|item| item.block().is_some()).map(|item| item.order.id.seq.get()).collect();
    assert_eq!(left, [3, 5, 7], "the calls that aren’t replaced by a command’s row");
    Ok(())
}
