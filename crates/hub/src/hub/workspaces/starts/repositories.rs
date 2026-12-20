//! Choosing a repository in the destination project by the name `list_projects` returns.

use protocol::client::{ApiError, ErrorCode};
use protocol::model::{Repository, by_id_or_name};
use protocol::words::{listed, one_of};

/// Why an agent's start names none of the selected project's repositories, in words that say which it has.
#[derive(thiserror::Error, Debug, PartialEq, Eq)]
pub(super) enum Unnamed {
    #[error("this project has {} repositories, so name one as repository: {}.", .names.len(), one_of(.names.iter().map(String::as_str)).unwrap_or_default())]
    OneOfMany { names: Vec<String> },
    #[error("this project has no repository named {asked}. It has {}.", listed(.names.iter().map(String::as_str)).unwrap_or_default())]
    NoSuch { asked: String, names: Vec<String> },
}

impl From<Unnamed> for ApiError {
    fn from(unnamed: Unnamed) -> Self {
        ApiError::new(ErrorCode::InvalidRequest, unnamed.to_string())
    }
}

/// The one of `repositories` that `asked` names, by its name or its ID, as the CLI finds one. Only a project with more
/// than one needs it named.
pub(super) fn named(repositories: &[Repository], asked: Option<&str>) -> Result<Repository, Unnamed> {
    let names = || repositories.iter().map(|repository| repository.name.clone()).collect::<Vec<_>>();
    let Some(asked) = asked else {
        return match repositories {
            [one] => Ok(one.clone()),
            _ => Err(Unnamed::OneOfMany { names: names() }),
        };
    };
    let found = by_id_or_name(repositories.iter(), asked, |repository| (repository.id.as_str(), &repository.name));
    match found.as_slice() {
        [one] => Ok((*one).clone()),
        _ => Err(Unnamed::NoSuch { asked: asked.to_string(), names: names() }),
    }
}

#[cfg(test)]
mod tests {
    use protocol::model::{Linking, RepoOrigin, Repository, Rev};

    use super::{Unnamed, named};

    fn repository(name: &str) -> Repository {
        Repository {
            id: format!("r-{name}").into(),
            project_id: "p".into(),
            name: name.into(),
            detached: false,
            short_name: None,
            origin: RepoOrigin::Checkout { path: format!("/{name}") },
            link: Linking::NoAddress,
            rev: Rev::default(),
        }
    }

    fn three() -> Vec<Repository> {
        ["web", "api", "notes"].map(repository).into()
    }

    /// By its name or its ID, and with none named in a project with one.
    #[test]
    fn a_start_makes_its_workspace_from_the_repository_it_names_or_the_only_one() {
        assert_eq!(named(&three(), Some("api")).unwrap().name, "api");
        assert_eq!(named(&three(), Some("r-notes")).unwrap().name, "notes");
        assert_eq!(named(&[repository("web")], None).unwrap().name, "web");
    }

    #[test]
    fn a_start_that_names_no_repository_of_a_project_with_several_or_one_it_doesnt_have_is_refused_naming_them() {
        let unnamed = named(&three(), None).unwrap_err();
        let no_such = named(&three(), Some("webb")).unwrap_err();

        assert_eq!(
            unnamed.to_string(),
            "this project has 3 repositories, so name one as repository: web, api or notes."
        );
        assert_eq!(no_such.to_string(), "this project has no repository named webb. It has web, api and notes.");
        assert!(matches!(unnamed, Unnamed::OneOfMany { .. }));
    }
}
