use protocol::model::GithubRepositoryName;
use protocol::worker::{Ask as _, AskReply, ProjectRead, ReadProject, RepositoryRead};

use super::keeps_its_form;

#[test]
fn reading_the_project_keeps_its_form() {
    let web = RepositoryRead {
        name: "web".into(),
        github: Some(GithubRepositoryName::named("getroundhouse/web")),
        asking: true,
    };
    let notes = RepositoryRead { name: "notes".into(), github: None, asking: false };
    let read = ProjectRead { images: Vec::new(), name: "site".into(), repositories: vec![web, notes] };

    keeps_its_form(&ReadProject.into_ask(), r#"{"method":"read_project"}"#);
    keeps_its_form(
        &AskReply::ProjectRead(read),
        r#"{"result":"project_read","name":"site","repositories":[{"name":"web","github":"getroundhouse/web","asking":true},{"name":"notes","asking":false}]}"#,
    );
}
