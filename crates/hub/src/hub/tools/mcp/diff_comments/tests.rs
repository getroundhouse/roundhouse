use protocol::model::{DiffComment, DiffSide, Rev};
use serde_json::json;

use super::*;

fn comment(path: &str, side: DiffSide, line: u32, text: &str) -> DiffComment {
    DiffComment {
        id: "c".into(),
        workspace_id: "w".into(),
        path: path.into(),
        side,
        line,
        text: text.into(),
        created_at_ms: 0,
        rev: Rev::default(),
    }
}

#[test]
fn an_empty_diff_has_an_empty_list_of_comments() {
    assert_eq!(describe(&[]), json!({"comments":[]}));
}

#[test]
fn the_side_and_multiline_text_of_each_comment_are_preserved_in_order() {
    let list = describe(&[
        comment("src/a.rs", DiffSide::New, 12, "Rename this"),
        comment("src/b.rs", DiffSide::Old, 3, "Why remove this?\nIt was used."),
    ]);

    assert_eq!(
        list,
        json!({"comments":[
            {"path":"src/a.rs","line":12,"side":"new","text":"Rename this"},
            {"path":"src/b.rs","line":3,"side":"old","text":"Why remove this?\nIt was used."}
        ]})
    );
}
