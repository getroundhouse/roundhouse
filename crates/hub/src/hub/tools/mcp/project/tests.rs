use protocol::model::GithubRepositoryName;
use protocol::worker::{ProjectRead, RepositoryRead};
use serde_json::json;

use super::*;

fn repository(name: &str, github: Option<&'static str>, asking: bool) -> RepositoryRead {
    RepositoryRead { name: name.into(), github: github.map(GithubRepositoryName::named), asking }
}

fn site(repositories: Vec<RepositoryRead>) -> ProjectRead {
    ProjectRead { images: Vec::new(), name: "site".into(), repositories }
}

#[test]
fn it_takes_nothing_and_only_reads() {
    let tool = definition();

    assert_eq!(tool["name"], "get_project");
    assert_eq!(tool["inputSchema"], json!({ "type": "object", "properties": {}, "additionalProperties": false }));
    assert_eq!(tool["annotations"], json!({ "readOnlyHint": true, "openWorldHint": false }));
}

#[test]
fn the_current_repository_is_named_among_those_the_agent_can_start_a_workspace_in() {
    let several = describe(&site(vec![
        repository("web", Some("getroundhouse/web"), true),
        repository("api", Some("getroundhouse/api"), false),
        repository("notes", None, false),
    ]));
    let one = describe(&site(vec![repository("web", Some("getroundhouse/web"), true)]));

    assert_eq!(
        several,
        json!({"name":"site","current_repository":"web","repositories":[
            {"name":"web","github":"getroundhouse/web"},{"name":"api","github":"getroundhouse/api"},{"name":"notes"}
        ]})
    );
    assert_eq!(
        one,
        json!({"name":"site","current_repository":"web","repositories":[{"name":"web","github":"getroundhouse/web"}]})
    );
}
