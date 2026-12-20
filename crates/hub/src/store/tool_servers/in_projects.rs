use std::collections::BTreeSet;

use protocol::model::ProjectId;

/// Which projects' agents have a tool server, as the hub keeps it. Each project's record lists the servers it has.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum InProjects {
    /// Each the hub has, and each it's given later, which a server added without a project is in.
    Every,
    /// Those `project_tool_servers` has a row of the server for.
    Only { projects: BTreeSet<ProjectId> },
    /// What only a newer build's row holds.
    Unknown,
}

impl InProjects {
    pub(crate) fn only<P: Into<ProjectId>>(projects: impl IntoIterator<Item = P>) -> Self {
        Self::Only { projects: projects.into_iter().map(Into::into).collect() }
    }

    /// `false` of a choice this build doesn't know, so none of its agents is given the server.
    pub(crate) fn has(&self, project: &ProjectId) -> bool {
        match self {
            Self::Every => true,
            Self::Only { projects } => projects.contains(project),
            Self::Unknown => false,
        }
    }

    /// Whether one project's agents could have a server of each, so the two need names agents tell apart. `true` of a
    /// choice this build doesn't know, which a newer build could read as any project.
    pub(crate) fn could_share_one_with(&self, other: &InProjects) -> bool {
        match (self, other) {
            (Self::Only { projects }, Self::Only { projects: others }) => !projects.is_disjoint(others),
            (Self::Only { projects }, Self::Every) | (Self::Every, Self::Only { projects }) => !projects.is_empty(),
            (Self::Every | Self::Unknown, Self::Every | Self::Unknown)
            | (Self::Only { .. }, Self::Unknown)
            | (Self::Unknown, Self::Only { .. }) => true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_projects_a_server_names_have_it_and_none_where_the_choice_isnt_known() {
        let only = InProjects::only(["r-1", "r-2"]);

        assert!(InProjects::Every.has(&"r-3".into()));
        assert!(only.has(&"r-1".into()) && only.has(&"r-2".into()));
        assert!(!only.has(&"r-3".into()));
        assert!(!InProjects::Unknown.has(&"r-1".into()));
    }

    #[test]
    fn two_servers_could_share_a_project_unless_each_names_projects_and_none_is_in_both() {
        let only = |projects: &[&str]| InProjects::only(projects.iter().copied());
        let (every, unknown) = (InProjects::Every, InProjects::Unknown);
        let cases = [
            (only(&["r-1"]), only(&["r-2"]), false),
            (only(&["r-1", "r-2"]), only(&["r-2", "r-3"]), true),
            (only(&["r-1"]), every.clone(), true),
            (every.clone(), every.clone(), true),
            // One in no project is given to no agent, so there's none to tell it from another.
            (only(&[]), every.clone(), false),
            (only(&[]), only(&[]), false),
            // A newer build could read it as any project.
            (only(&["r-1"]), unknown.clone(), true),
            (unknown.clone(), every, true),
            (unknown.clone(), unknown, true),
        ];

        for (one, other, could) in cases {
            assert_eq!(one.could_share_one_with(&other), could, "{one:?} and {other:?}");
            assert_eq!(other.could_share_one_with(&one), could, "{other:?} and {one:?}");
        }
    }
}
