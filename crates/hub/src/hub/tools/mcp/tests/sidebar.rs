use protocol::client::sidebar::SidebarClient;
use rrpc::Update;
use serde_json::{Value, json};

use super::*;

async fn call(server: &Server, key: &str, name: &str, args: Value) -> Value {
    let call = body("tools/call", &json!({"name":name, "arguments":args}));
    let reply = server.forward(key, said(), &call).await;
    let result = &reply["result"];
    assert_eq!(result["isError"], false, "{result}");
    result["structuredContent"].clone()
}

#[tokio::test]
async fn an_agent_can_group_work_across_projects_and_retries_preserve_later_changes() {
    let server = Server::new();
    let other = server.foreign_chat();
    let api = SidebarClient::new(server.hub.seven_for_test("phone", tokio::runtime::Handle::current()));
    let mut watch = api.current().watch().await.unwrap();
    let create = || call(&server, "one", "create_workspace_section", json!({"name":"Routes","icon":"route"}));
    let first = create().await;
    let Update::Value(new) = waiting::task::for_signal("agent created a section", watch.next()).await.unwrap() else {
        panic!()
    };
    assert_eq!(new.sections[0].id.as_str(), first["section_id"]);
    assert_eq!(create().await, first);
    let id = &first["section_id"];
    let second = call(&server, "two", "create_workspace_section", json!({"name":"Fares"})).await;
    let place = |key, workspace, section_id: &Value| {
        call(&server, key, "move_workspace_to_section", json!({"workspace":workspace,"section_id":section_id}))
    };
    let own = "roundhouse://workspace/w";
    let foreign = "roundhouse://workspace/elsewhere";
    place("own", own, id).await;
    place("other", foreign, id).await;
    let list = || call(&server, "read", "list_workspace_sections", json!({}));
    assert_eq!(
        list().await,
        json!({"sections":[
            {"section_id":id,"name":"Routes","icon":"route","workspaces":[foreign,own]},
            {"section_id":second["section_id"],"name":"Fares","workspaces":[]}
        ]})
    );
    assert_eq!(server.hub.store.get_workspace(&other.workspace_id).unwrap().project_id.as_str(), "other");

    call(&server, "rename", "rename_workspace_section", json!({"section_id":id,"name":"Map"})).await;
    call(&server, "last", "reorder_workspace_section", first.clone()).await;
    place("move", foreign, &second["section_id"]).await;
    place("other", foreign, id).await;
    let listed = list().await;
    assert_eq!(listed["sections"][1], json!({"section_id":id,"name":"Map","workspaces":[own]}));
    assert_eq!(listed["sections"][0]["workspaces"], json!([foreign]));

    call(&server, "remove", "remove_workspace_section", first).await;
    call(&server, "clear", "move_workspace_to_section", json!({"workspace":foreign})).await;
    assert_eq!(list().await, json!({"sections":[{"section_id":second["section_id"],"name":"Fares","workspaces":[]}]}));
}

#[tokio::test]
async fn invalid_section_edits_do_not_create_or_move_anything() {
    let server = Server::new();
    for (name, args, code) in [
        ("create_workspace_section", json!({"name":" "}), "invalid_input"),
        ("create_workspace_section", json!({"name":"Routes","icon":"missing"}), "invalid_input"),
        ("move_workspace_to_section", json!({"workspace":"roundhouse://chat/s"}), "invalid_input"),
        (
            "move_workspace_to_section",
            json!({"workspace":"roundhouse://workspace/w","section_id":"missing"}),
            "refused",
        ),
        ("move_workspace_to_section", json!({"workspace":"roundhouse://workspace/missing"}), "refused"),
    ] {
        let request = body("tools/call", &json!({"name":name, "arguments":args}));
        let answer = answered(&server, &said(), &request).await.to_json();
        assert_eq!(support::problem(&answer["result"])["code"], code);
    }
    assert_eq!(call(&server, "read", "list_workspace_sections", json!({})).await, json!({"sections":[]}));
}
