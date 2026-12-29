//! Client 7 starts with an application call.

use crate::client_to_hub::{INITIAL_READ, OPEN};

pub struct ClientV7;

impl rrpc::Profile for ClientV7 {
    const WIRE: rrpc::Wire = rrpc::Wire::new("roundhouse/client/7", 8 << 20).zstd();
}

#[rrpc::protocol(
    profile = ClientV7,
    caller = rrpc::Side::Initiator,
    subscription_open_timeout = OPEN,
    subscription_read_timeout = INITIAL_READ,
)]
pub trait ClientToHub:
    crate::client::projects::Projects
    + crate::client::account_limits::AccountLimits
    + crate::client::accounts::AgentAccounts
    + crate::client::agent_catalog::AgentCatalog
    + crate::client::attachments::Attachments
    + crate::client::aws::Aws
    + crate::client::github_accounts::GithubLogins
    + crate::client::hub::Hub
    + crate::client::telemetry::Telemetry
    + crate::client::updates::HubUpdates
    + crate::client::sidebar::Sidebar
    + crate::client::startup::HubStartup
    + crate::client::roundhouse_link::RoundhouseLink
    + crate::client::switches::HubSwitches
    + crate::client::connection::Connection
    + crate::terminal::reads::Terminals
    + crate::client::machines::Machines
    + crate::client::mcp_oauth::McpOAuth
    + crate::client::pairing::Pairing
    + crate::client::proposals::Proposals
    + crate::client::providers::Providers
    + crate::client::transcripts::Transcripts
    + crate::client::chats::Chats
    + crate::client::prompts::Prompts
    + crate::client::chat_drafts::ChatDrafts
    + crate::client::chat_controls::ChatControls
    + crate::client::voice::Voice
    + crate::client::workspaces::Workspaces
    + crate::computer::services::ComputerAccess
{
}

/// The hub calls back only a client that has offered its computer on this connection.
#[rrpc::protocol(
    profile = ClientV7,
    caller = rrpc::Side::Responder,
    subscription_open_timeout = OPEN,
    subscription_read_timeout = INITIAL_READ,
)]
pub trait HubToClient: crate::computer::services::CommandExecutor + rrpc_jobs::Jobs {}

#[cfg(feature = "testing")]
impl ClientToHub {
    pub fn client(link: impl rrpc::Link) -> rrpc::Client {
        rrpc::Client::new(Self::spec(), link)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::ClientToHub;

    #[test]
    fn hub_status_is_the_only_process_and_activity_read() {
        let spec = ClientToHub::spec();
        assert_eq!(spec.method("Hub.status").unwrap().kind, rrpc::Kind::State);
        assert_eq!(spec.method("Hub.inspect").unwrap_err(), rrpc::Error::Unsupported);
    }

    #[test]
    fn a_hubs_system_permissions_are_followed_and_checked_apart() {
        let spec = ClientToHub::spec();
        assert_eq!(spec.method("Hub.system_permissions").unwrap().kind, rrpc::Kind::State);
        assert_eq!(spec.method("Hub.refresh_system_permissions").unwrap().kind, rrpc::Kind::Command);
    }

    #[test]
    fn a_starting_hub_says_how_far_it_has_got_in_one_read() {
        assert_eq!(ClientToHub::spec().method("HubStartup.current").unwrap().kind, rrpc::Kind::State);
    }

    #[test]
    fn the_catalog_streams_agents_and_models_while_refresh_and_attachments_stay_bounded() {
        let spec = ClientToHub::spec();
        assert_eq!(spec.method("AgentCatalog.current").unwrap().kind, rrpc::Kind::State);
        assert_eq!(spec.method("AgentCatalog.agent_list").unwrap_err(), rrpc::Error::Unsupported);
        let refresh = spec.method("AgentCatalog.refresh").unwrap();
        assert_eq!(refresh.kind, rrpc::Kind::Command);
        assert_eq!(refresh.timeout, Some(Duration::from_secs(3)));
        assert!(!refresh.ordered);
        let attachments = spec.method("Attachments.location").unwrap();
        assert_eq!(attachments.kind, rrpc::Kind::Query);
        assert_eq!(attachments.timeout, Some(Duration::from_secs(3)));
        assert!(!attachments.ordered);
    }

    #[test]
    fn project_reads_and_renames_use_the_application_connection() {
        let spec = ClientToHub::spec();
        assert_eq!(spec.direction, "ClientToHub");
        assert_eq!(spec.method("Projects.summaries").unwrap().kind, rrpc::Kind::State);
        assert_eq!(spec.method("Projects.github_repositories").unwrap().kind, rrpc::Kind::Query);
        assert_eq!(spec.method("Projects.repository_owners").unwrap().kind, rrpc::Kind::Query);
        assert_eq!(spec.method("Projects.add").unwrap().kind, rrpc::Kind::Command);
        assert_eq!(spec.method("Projects.cancel_add").unwrap().kind, rrpc::Kind::Command);
        assert_eq!(spec.method("Projects.check_folder").unwrap().kind, rrpc::Kind::Query);
        assert_eq!(spec.method("Projects.progress").unwrap().kind, rrpc::Kind::State);
        let rename = spec.method("Projects.rename").unwrap();
        assert_eq!(rename.kind, rrpc::Kind::Command);
        assert_eq!(rename.timeout, Some(Duration::from_secs(3)));
        assert_eq!(spec.open_timeout, Duration::from_secs(3));
        assert_eq!(spec.read_timeout, Duration::from_secs(5));
    }

    #[test]
    fn chat_changes_are_bounded_commands_without_a_connection_wide_order() {
        let spec = ClientToHub::spec();
        for name in [
            "Chats.create",
            "Chats.ensure_open",
            "Chats.close",
            "Chats.reopen",
            "ChatControls.choose_model",
            "ChatControls.set_mode",
            "ChatControls.assign_account",
            "ChatControls.change_goal",
            "ChatControls.reload_tool_server",
            "Voice.start",
        ] {
            let method = spec.method(name).unwrap();
            assert_eq!(method.kind, rrpc::Kind::Command, "{name}");
            assert_eq!(method.timeout, Some(crate::client_to_hub::RPC_TIMEOUT), "{name}");
            assert!(!method.ordered, "{name}");
        }
    }

    #[test]
    fn telemetry_is_an_independent_bounded_command() {
        let method = ClientToHub::spec().method("Telemetry.submit").unwrap();
        assert_eq!(method.kind, rrpc::Kind::Command);
        assert_eq!(method.timeout, Some(Duration::from_secs(3)));
        assert!(!method.ordered);
    }

    #[test]
    fn service_updates_allow_more_time_for_a_fresh_feed_check() {
        let spec = ClientToHub::spec();
        assert_eq!(spec.method("HubUpdates.current").unwrap().kind, rrpc::Kind::State);
        let update = spec.method("HubUpdates.update").unwrap();
        assert_eq!(update.kind, rrpc::Kind::Command);
        assert_eq!(update.timeout, Some(Duration::from_secs(3)));
        let set = spec.method("HubUpdates.set_channel").unwrap();
        assert_eq!(set.kind, rrpc::Kind::Command);
        assert_eq!(set.timeout, Some(Duration::from_secs(3)));
        for name in ["HubUpdates.check_and_update", "HubUpdates.check"] {
            let check = spec.method(name).unwrap();
            assert_eq!(check.kind, rrpc::Kind::Command);
            assert_eq!(check.timeout, Some(Duration::from_mins(2)));
        }
    }

    #[test]
    fn every_accounts_limits_are_one_read() {
        assert_eq!(ClientToHub::spec().method("AccountLimits.heard").unwrap().kind, rrpc::Kind::State);
    }

    #[test]
    fn hub_switches_share_one_read_and_have_a_bounded_write() {
        let spec = ClientToHub::spec();
        assert_eq!(spec.method("HubSwitches.current").unwrap().kind, rrpc::Kind::State);
        let set = spec.method("HubSwitches.set").unwrap();
        assert_eq!(set.kind, rrpc::Kind::Command);
        assert_eq!(set.timeout, Some(Duration::from_secs(3)));
    }

    #[test]
    fn the_public_address_is_one_read_and_trying_it_now_is_a_bounded_command() {
        let spec = ClientToHub::spec();
        assert_eq!(spec.method("RoundhouseLink.public_address").unwrap().kind, rrpc::Kind::State);
        let again = spec.method("RoundhouseLink.try_public_address").unwrap();
        assert_eq!(again.kind, rrpc::Kind::Command);
        assert_eq!(again.timeout, Some(Duration::from_secs(3)));
    }

    #[test]
    fn activity_is_ordered_and_never_replayed() {
        let method = ClientToHub::spec().method("Connection.set_activity").unwrap();
        assert_eq!(method.kind, rrpc::Kind::Command);
        assert_eq!(method.timeout, Some(Duration::from_secs(3)));
        assert!(method.ordered);
    }

    #[test]
    fn terminal_reads_are_independent_and_bounded() {
        for name in ["Terminals.rows", "Terminals.bounds", "Terminals.text"] {
            let method = ClientToHub::spec().method(name).unwrap();
            assert_eq!(method.kind, rrpc::Kind::Query);
            assert_eq!(method.timeout, Some(Duration::from_secs(3)));
            assert!(!method.ordered);
        }
    }

    #[test]
    fn machine_details_are_a_snapshot_and_settings_changes_are_independent_commands() {
        let spec = ClientToHub::spec();
        for (name, kind) in [
            ("Machines.info", rrpc::Kind::Query),
            ("Machines.permissions", rrpc::Kind::Query),
            ("Machines.choose_local_cli", rrpc::Kind::Command),
            ("Machines.save_workspace_scripts", rrpc::Kind::Command),
        ] {
            let method = spec.method(name).unwrap();
            assert_eq!(method.kind, kind);
            assert_eq!(method.timeout, Some(Duration::from_secs(3)));
            assert!(!method.ordered);
        }
    }

    #[test]
    fn a_provider_test_is_an_independent_read_with_one_external_deadline() {
        let method = ClientToHub::spec().method("Providers.test").unwrap();
        assert_eq!(method.kind, rrpc::Kind::Query);
        assert_eq!(method.timeout, Some(Duration::from_secs(15)));
        assert!(!method.ordered);
    }

    #[test]
    fn a_transcript_has_one_live_window_and_orders_only_its_moves() {
        let spec = ClientToHub::spec();
        assert_eq!(spec.method("Transcripts.follow").unwrap().kind, rrpc::Kind::Live);
        assert_eq!(spec.method("Transcripts.outline").unwrap().kind, rrpc::Kind::Live);
        assert_eq!(spec.method("Transcripts.find").unwrap().kind, rrpc::Kind::Snapshot);
        let movement = spec.method("Transcripts.move_window").unwrap();
        assert_eq!(movement.kind, rrpc::Kind::Command);
        assert!(movement.ordered);
        assert_eq!(movement.timeout, Some(Duration::from_secs(3)));
        assert_eq!(spec.method("Transcripts.page").unwrap_err(), rrpc::Error::Unsupported);
    }

    #[test]
    fn history_searches_and_previews_are_independent_reads() {
        for (name, seconds) in [
            ("Proposals.revisions", 5),
            ("Transcripts.search", 5),
            ("Transcripts.preview", 3),
            ("Transcripts.read_part", 3),
            ("Transcripts.approval", 3),
        ] {
            let method = ClientToHub::spec().method(name).unwrap();
            assert_eq!(method.kind, rrpc::Kind::Query);
            assert_eq!(method.timeout, Some(Duration::from_secs(seconds)));
            assert!(!method.ordered);
        }
    }
}
