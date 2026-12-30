//! One worker does all of a workspace's work, every chat's included, so this card is the workspace's, not a chat's.

use client_core::records::{Snapshot, WorkerBuild};
use client_ui::WorkspaceDetails;
use gpui_kit::{Anchor, IntoElement, ParentElement as _, Role, SharedString, StyleRefinement, Styled as _, div};
use look::{HoverCard, Typeset as _};
use protocol::client::chat_lists::WorkspaceRow;
use protocol::model::PORTS_PER_WORKSPACE;
#[cfg(test)]
use protocol::model::Workspace;

use crate::warnings::{self, OpenGit, Warning};

/// A warning's Open Settings does what `open_git` does.
pub(super) fn card(
    name: impl IntoElement + 'static,
    said: Said,
    location: Option<String>,
    open_git: OpenGit,
) -> HoverCard {
    let description = said.warning.as_ref().map_or_else(
        || "Workspace details".to_string(),
        |warning| {
            let read = warning.read.as_deref().unwrap_or_default();
            format!("Workspace details. {} {} {read}", crate::warnings::sentence(&warning.wrong), warning.then)
        },
    );
    // It holds a button, so it waits a moment for the pointer to cross from the name to it.
    look::hover_card_with_a_button("workspace-card-hover")
        .anchor(Anchor::TopLeft)
        .fades()
        .dismissible()
        // So the name can still give way to the button beside it, and end in an ellipsis.
        .trigger_style(StyleRefinement::default().min_w_0().overflow_hidden())
        .on_focus(Role::Group, said.details.name.clone(), description)
        .trigger(name)
        .content(move |_, window, cx| {
            let warning = said.warning.as_ref().map(|w| warnings::drawn(w, &open_git, window, cx));
            let path =
                location.as_ref().map(|text| div().typeset_code(window, cx).child(text.clone()).into_any_element());
            said.details.popover(warning.into_iter().chain(path), window, cx)
        })
}

/// The path, the version and the ports are each left out while they aren't known.
pub(super) struct Said {
    warning: Option<Warning>,
    details: WorkspaceDetails,
}

impl Said {
    pub(super) fn of(
        records: &Snapshot,
        providers: Option<&protocol::client::providers::Configurations>,
        workspace: &WorkspaceRow,
        hub_version: &str,
        here: bool,
        warning: Option<Warning>,
    ) -> Self {
        let hub = (!hub_version.is_empty()).then(|| SharedString::from(hub_version.to_string()));
        let (version, moving_to) = match records.worker_build(workspace) {
            WorkerBuild::NotKnown => (None, None),
            WorkerBuild::Other(build) => {
                let moving_to = hub.filter(|hub| hub != build);
                (Some(SharedString::from(build.to_string())), moving_to)
            }
        };
        // A workspace from before each had its own ports has none.
        let detail = records.workspace_detail(&workspace.id);
        let ports = detail.map(|detail| detail.port_base).filter(|&base| base > 0).map(|base| {
            let last = base.saturating_add(PORTS_PER_WORKSPACE - 1);
            format!("{base}–{last}").into()
        });
        Self {
            warning,
            details: WorkspaceDetails {
                id: workspace.id.clone(),
                name: workspace.name.clone().into(),
                path: detail.and_then(|detail| detail.path.clone()).map(SharedString::from),
                version,
                moving_to,
                runs_on: crate::names::runs_on(
                    providers,
                    workspace,
                    if here { crate::names::THIS_MACHINE } else { "This hub" },
                ),
                ports,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use client_core::records::HubRecords;
    use protocol::client::providers::Configurations;
    use protocol::model::{ConfiguredProvider, Observed, OtherBuild, ProviderSettings, ProviderStatus, Rev};

    use super::*;

    fn aspen() -> Workspace {
        Workspace { path: Some("/workspaces/aspen".into()), port_base: 4000, ..protocol::fixtures::workspace("w") }
    }

    fn said_of(workspace: &Workspace, other: Option<OtherBuild>, hub_version: &str) -> WorkspaceDetails {
        let row = WorkspaceRow::from(workspace);
        let mut detail = protocol::client::workspaces::WorkspaceDetail::from(workspace.clone());
        if let Some(value) = other {
            detail.build = Observed::Current { value };
        }
        let mut held = HubRecords::default();
        held.apply_workspaces(
            protocol::client::chat_lists::WorkspaceIndex { workspaces: vec![row.clone().into()] }.into(),
        );
        held.apply_detail(detail.into());
        Said::of(&held.snapshot(), None, &row, hub_version, true, None).details
    }

    #[test]
    fn only_local_on_this_hub_names_this_computer_and_a_missing_provider_keeps_its_id() {
        let records = HubRecords::default().snapshot();
        let workspace = aspen();
        assert_eq!(
            Said::of(&records, None, &WorkspaceRow::from(&workspace), "", false, None).details.runs_on.as_ref(),
            "This hub"
        );
        assert_eq!(
            Said::of(&records, None, &WorkspaceRow::from(&workspace), "", true, None).details.runs_on.as_ref(),
            crate::names::THIS_MACHINE
        );
        let remote = Workspace { provider: "retired".into(), ..workspace };
        assert_eq!(said_of(&remote, None, "").runs_on.as_ref(), "retired");

        let saved = ConfiguredProvider {
            name: remote.provider.clone(),
            settings: Some(ProviderSettings { label: Some("Build Mac".into()), ..Default::default() }),
            kind: None,
            is_default: false,
            status: ProviderStatus::Disconnected,
            rev: Rev::new(1),
        };
        let providers = Configurations { through: saved.rev, items: vec![saved], display: BTreeMap::new() };
        assert_eq!(
            crate::names::runs_on(Some(&providers), &WorkspaceRow::from(&remote), "Studio").as_ref(),
            "Build Mac"
        );
    }

    /// The hub names a worker's build only when it isn't the hub's build.
    #[test]
    fn a_workspace_whose_worker_isn_t_known_says_no_version() {
        let said = said_of(&aspen(), None, "1.0.0");
        let unnamed = said_of(&aspen(), Some(OtherBuild { said: None }), "1.0.0");

        assert_eq!((said.version, said.moving_to), (None, None));
        assert_eq!((unnamed.version, unnamed.moving_to), (None, None), "nor one whose worker's hello named none");
        assert_eq!(said.ports.as_deref(), Some("4000–4009"));
        assert_eq!(said.path.as_deref(), Some("/workspaces/aspen"));
    }

    #[test]
    fn a_workspace_still_on_another_build_says_which_and_what_it_moves_to() {
        let said = said_of(&aspen(), Some(OtherBuild { said: Some("0.9.0".into()) }), "1.0.0");

        assert_eq!((said.version.as_deref(), said.moving_to.as_deref()), (Some("0.9.0"), Some("1.0.0")));
    }

    #[test]
    fn what_isn_t_known_is_left_out() {
        let workspace = Workspace { path: None, port_base: 0, ..aspen() };

        let said = said_of(&workspace, None, "");

        assert_eq!((said.path, said.version, said.ports), (None, None, None));
    }
}
