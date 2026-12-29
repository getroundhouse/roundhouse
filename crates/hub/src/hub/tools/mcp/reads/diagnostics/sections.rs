#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Detail {
    #[default]
    Summary,
    Full,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Scope {
    Workspace,
    Chat,
}

// The tool schema, filtering, and read plan share one set of section keys.
macro_rules! sections {
    ($($variant:ident, $key:literal, $scope:ident;)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub(in crate::hub::tools::mcp::reads) enum Section {
            $($variant,)*
        }

        impl Section {
            pub(in crate::hub::tools::mcp::reads) const ALL:&[Self]=&[$(Self::$variant,)*];

            pub(in crate::hub::tools::mcp::reads) fn key(self)->&'static str {
                match self { $(Self::$variant => $key,)* }
            }

            fn workspace(self)->bool {
                let scope=match self { $(Self::$variant => Scope::$scope,)* };
                scope==Scope::Workspace
            }
        }
    }
}

sections! {
    Hub, "hub", Workspace;
    Workspace, "workspace", Workspace;
    Worker, "worker", Workspace;
    Run, "run", Chat;
    Delivery, "delivery", Chat;
    Model, "model", Chat;
    Titles, "titles", Chat;
    Login, "login", Chat;
    Tools, "tools", Chat;
    Resources, "resources", Workspace;
    Failure, "failure", Chat;
}

#[derive(Default, Debug)]
pub(super) struct Selection {
    pub(super) sections: Option<Vec<Section>>,
    pub(super) detail: Detail,
}

impl Selection {
    pub(super) fn requested(&self, workspace_only: bool) -> impl Iterator<Item = Section> + '_ {
        Section::ALL.iter().copied().filter(move |section| {
            (!workspace_only || section.workspace())
                && self.sections.as_ref().is_none_or(|requested| requested.contains(section))
        })
    }

    pub(super) fn reads_history(&self) -> bool {
        self.requested(false).any(|section| {
            matches!(
                section,
                Section::Run | Section::Delivery | Section::Model | Section::Titles | Section::Login | Section::Failure
            )
        })
    }
}
