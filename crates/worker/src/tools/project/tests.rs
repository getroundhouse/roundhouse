use protocol::model::GithubRepositoryName;
use protocol::worker::{ProjectRead, RepositoryRead};
use serde_json::json;

use super::*;

fn repository(name: &str, github: Option<&'static str>, asking: bool) -> RepositoryRead {
    RepositoryRead { name: name.into(), github: github.map(GithubRepositoryName::named), asking }
}

fn site(repositories: Vec<RepositoryRead>) -> ProjectRead {
    ProjectRead { name: "site".into(), repositories }
}

#[test]
fn it_takes_nothing_and_only_reads() {
    let tool = definition();

    assert_eq!(tool["name"], "get_project");
    assert_eq!(tool["inputSchema"], json!({ "type": "object", "properties": {}, "additionalProperties": false }));
    assert_eq!(tool["annotations"], json!({ "readOnlyHint": true, "openWorldHint": false }));
}

#[test]
fn each_repository_is_a_line_with_its_name_on_github_and_whether_this_workspace_is_in_it() {
    let several = describe(&site(vec![
        repository("web", Some("getroundhouse/web"), true),
        repository("api", Some("getroundhouse/api"), false),
        repository("notes", None, false),
    ]));
    let one = describe(&site(vec![repository("web", Some("getroundhouse/web"), true)]));

    assert_eq!(
        several,
        "This project is site. Its repositories:\n\
         - web, getroundhouse/web on GitHub. This workspace is in it.\n\
         - api, getroundhouse/api on GitHub.\n\
         - notes."
    );
    assert_eq!(
        one,
        "This project is site. Its repository:\n- web, getroundhouse/web on GitHub. This workspace is in it."
    );
}
