use protocol::capability::calls::Call;
use serde_json::json;

use super::directed;

#[test]
fn only_successful_roundhouse_changes_get_a_past_tense_line() {
    use super::Action;
    use crate::follows::Subject;

    let action = |server: &str, tool: &str, input, success: Option<&str>| {
        let call = Call::Mcp { server: server.into(), tool: tool.into(), input };
        directed(&call, success)
    };
    let workspace = json!({"workspace":"roundhouse://workspace/parser"});
    let success = Some("{}");
    assert_eq!(action("roundhouse", "archive_workspace", workspace.clone(), None), None);
    assert_eq!(action("another", "archive_workspace", workspace.clone(), success), None);
    assert_eq!(action("roundhouse", "close_chat", workspace.clone(), success), None);
    assert_eq!(
        action(
            "roundhouse",
            "archive_workspace",
            workspace.clone(),
            Some("This workspace will be archived automatically when you finish this turn.")
        ),
        None
    );
    let later = json!({"workspace": workspace["workspace"], "after_turn": "After this turn."});
    assert_eq!(action("roundhouse", "archive_workspace", workspace.clone(), Some(&later.to_string())), None);
    assert_eq!(
        action("roundhouse", "archive_workspace", workspace.clone(), Some(&workspace.to_string())),
        Some((Subject::Workspace("parser".into()), Action::Archive))
    );
    let mut chat = json!({"chat":"roundhouse://chat/review","title":"Check"});
    assert_eq!(action("roundhouse", "change_chat", chat.clone(), success).unwrap().1, Action::RenameChat);
    chat["effort"] = json!("high");
    assert_eq!(action("roundhouse", "change_chat", chat, success).unwrap().1, Action::ChangeChat);
}
