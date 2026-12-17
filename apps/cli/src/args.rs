use std::path::PathBuf;

use clap::builder::{PossibleValuesParser, TypedValueParser};
use clap::{Parser, Subcommand};
use client_core::ControlConnection;
use protocol::capability::settings::Effort;
use protocol::model::{AgentKind, ApprovalId, ClientMessageId, ModelName, Seq};

use crate::modes::ModeName;

#[derive(Parser)]
#[command(name = "roundhouse", version = crate::BUILD.version(), about = "Run coding agents in parallel, each in its own worktree")]
#[command(after_help = include_str!("../../../tools/package/minicbor.txt"))]
pub(crate) struct Args {
    #[command(subcommand)]
    pub(crate) command: Cmd,
}

#[derive(Subcommand)]
pub(crate) enum Cmd {
    /// Pair and manage devices that can reach this hub over the network.
    #[command(subcommand)]
    Device(DeviceCmd),
    /// Inspect or stop the hub. It starts by itself when a command needs it.
    #[command(subcommand)]
    Hub(HubCmd),
    #[command(subcommand)]
    Repo(RepoCmd),
    /// Workspaces: one worktree and branch per piece of work.
    #[command(subcommand, alias = "ws")]
    Workspace(WorkspaceCmd),
    #[command(subcommand)]
    Session(SessionCmd),
    /// What each kind of agent the hub runs is offered: its models, efforts and approval modes, with what a chat starts
    /// with marked.
    Agents,
    /// Send a prompt, then follow until the agent stops working.
    Send {
        /// A session ID or prefix, or a workspace name for its newest session.
        session: String,
        prompt: String,
        /// Return as soon as the prompt is recorded.
        #[arg(long)]
        no_follow: bool,
        /// Makes retrying safe: the same ID is only ever recorded once.
        #[arg(long)]
        client_msg_id: Option<ClientMessageId>,
        /// A file to send with the prompt, of any kind, which the agent finds in its worktree. Can be given more
        /// than once, and with any, the prompt can be "".
        #[arg(long, value_name = "PATH")]
        attach: Vec<PathBuf>,
    },
    /// Follow a session's events from any point in its history.
    Attach {
        session: String,
        /// The first event to show. Defaults to the whole history.
        #[arg(long, value_parser = seq(), default_value_t = Seq::FIRST)]
        from: Seq,
        /// Stop once the agent is no longer working.
        #[arg(long)]
        until_idle: bool,
        /// Print events as JSON, one per line, without following streaming text.
        #[arg(long)]
        json: bool,
    },
    /// Print a range of a session's events and exit.
    Log {
        session: String,
        #[arg(long, value_parser = seq(), default_value_t = Seq::FIRST)]
        from: Seq,
        #[arg(long, default_value_t = 500)]
        limit: u32,
        /// Print each event as JSON, including the agent's original line.
        #[arg(long)]
        raw: bool,
    },
    /// Answer an approval the agent is waiting on.
    Approve {
        session: String,
        approval_id: ApprovalId,
        /// Refuse, with this message to the agent.
        #[arg(long)]
        deny: Option<String>,
    },
    /// Answer a question the agent asked.
    Answer { session: String, approval_id: ApprovalId, question: String, answer: String },
    /// Stop the agent's current turn. The session stays usable.
    Cancel { session: String },
    /// Ask the agent to compact its conversation now, rather than when its context fills. Asked while it's on a turn,
    /// it waits in the queue until the turn ends.
    Compact {
        session: String,
        /// What to keep, in your own words.
        #[arg(long)]
        keep: Option<String>,
    },
}

/// Whose hub a command acts on, and which build of `roundhouse` does it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Acts {
    /// On a hub an administrator names, for its user: installing a service and removing one.
    ForAnother,
    /// On its caller's hub, as the build it was run from. An installer and a hub updating itself run these of the build
    /// they're putting in place, which the hub's own build may be older than.
    AsThisBuild,
    /// On its caller's hub, as that hub's build where a service runs it. A service's hub updates itself, and so gets
    /// ahead of the `roundhouse` it was installed with.
    AsTheHubsBuild,
}

impl Cmd {
    /// The application connection for a client command. Hub administration connects separately.
    pub(crate) fn control(&self) -> ControlConnection {
        match self {
            Self::Agents | Self::Device(DeviceCmd::Pair) | Self::Repo(RepoCmd::List) => ControlConnection::OnlyOnSix,
            Self::Device(DeviceCmd::List | DeviceCmd::Revoke { .. })
            | Self::Repo(RepoCmd::Add { .. })
            | Self::Workspace(_)
            | Self::Session(_)
            | Self::Send { .. }
            | Self::Attach { .. }
            | Self::Log { .. }
            | Self::Approve { .. }
            | Self::Answer { .. }
            | Self::Cancel { .. }
            | Self::Compact { .. } => ControlConnection::Required,
            Self::Hub(_) => unreachable!("hub commands open their own connections"),
        }
    }

    /// Names every command, so that one added here is given a kind.
    pub(crate) fn acts(&self) -> Acts {
        match self {
            Self::Hub(HubCmd::Install { .. } | HubCmd::Uninstall) => Acts::ForAnother,
            // `hub stop` works on a hub of any version.
            Self::Hub(HubCmd::Place | HubCmd::Running | HubCmd::AutoUpdate { .. } | HubCmd::Stop) => Acts::AsThisBuild,
            Self::Hub(HubCmd::Status | HubCmd::Update)
            | Self::Device(_)
            | Self::Repo(_)
            | Self::Workspace(_)
            | Self::Session(_)
            | Self::Agents
            | Self::Send { .. }
            | Self::Attach { .. }
            | Self::Log { .. }
            | Self::Approve { .. }
            | Self::Answer { .. }
            | Self::Cancel { .. }
            | Self::Compact { .. } => Acts::AsTheHubsBuild,
        }
    }
}

#[derive(Subcommand)]
pub(crate) enum HubCmd {
    Status,
    Stop,
    /// Update a hub installed as a service to the release `hub status` says it would update to. It downloads it, checks
    /// it, and restarts on it, and agents at work keep running.
    Update,
    /// Make this build's hub a service that starts at boot, with nobody logged in, and start it. Run it as an
    /// administrator, with sudo. It keeps a copy of this build for every user of the machine, and puts `roundhouse` on
    /// their PATH. Run again, it moves the service to the build it's run from, unless the hub has updated itself to a
    /// newer one.
    Install {
        /// Who the hub runs as, which is whoever ran sudo if it's left out. Its data, and the builds it runs, go in
        /// that user's data directory.
        #[arg(long)]
        user: Option<String>,
        /// Whether the hub updates itself once nobody is using a client of it, as it does until this turns it off.
        /// Left out, it stays as it was.
        #[arg(long, value_name = "true|false")]
        auto_update: Option<bool>,
    },
    /// Remove the service `hub install` made, which stops its hub, and the `roundhouse` it put on the PATH. The hub's
    /// data and its builds stay where they are.
    Uninstall,
    /// An older hub runs a newer release's to update to it, so it keeps taking no arguments and finding where to place
    /// the build from its environment, as `docs/principles/versions.md` says.
    #[command(hide = true)]
    Place,
    /// `hub install` runs this as the hub's user, to learn which hub has their data directory without connecting to it
    /// as the administrator. It prints that hub's status as JSON, or `null` where none is running. `hub install` runs
    /// only its own build's, so what this prints can change.
    #[command(hide = true)]
    Running,
    /// `hub install --auto-update` runs this as the hub's user once the service's hub answers, to change the setting
    /// without connecting to the hub as the administrator. It prints whether the hub now updates itself, as JSON, or
    /// `null` where it doesn't read the update feed. `hub install` runs only its own build's, so what this prints can
    /// change.
    #[command(hide = true)]
    AutoUpdate {
        #[arg(value_name = "true|false", action = clap::ArgAction::Set)]
        on: bool,
    },
}

#[derive(Subcommand)]
pub(crate) enum RepoCmd {
    /// Register a local git repository.
    Add {
        path: String,
    },
    List,
}

#[derive(Subcommand)]
pub(crate) enum WorkspaceCmd {
    /// Create a worktree on a new branch.
    Create {
        /// A project name or ID.
        project: String,
        /// Repository name or ID, required when the project has more than one.
        #[arg(long)]
        repository: Option<String>,
        #[arg(long)]
        name: Option<String>,
        /// Branch from this ref. Defaults to the repository's default branch, fetched first.
        #[arg(long)]
        base: Option<String>,
        /// Where it runs, such as local, by the provider's name. Defaults to the project's provider.
        #[arg(long)]
        provider: Option<String>,
    },
    List {
        /// Include archived workspaces.
        #[arg(long)]
        all: bool,
    },
    /// Remove the worktree and keep the branch and history.
    Archive {
        workspace: String,
        /// Archive even if that stops work in a chat or loses uncommitted changes or commits on no branch.
        #[arg(long)]
        force: bool,
    },
    /// Bring back an archived workspace's worktree.
    Restore {
        workspace: String,
    },
    /// Change what it's called. Its name, which is its directory and the folder of its branches, stays.
    Rename {
        workspace: String,
        title: String,
    },
    Status {
        workspace: String,
    },
    /// Everything this branch changes against its base.
    Diff {
        workspace: String,
    },
}

#[derive(Subcommand)]
pub(crate) enum SessionCmd {
    /// Start a session. Nothing runs until the first prompt.
    New {
        workspace: String,
        /// The coding agent to run. Leave out to use the hub's default.
        #[arg(long, value_parser = agent_kind())]
        agent: Option<AgentKind>,
        /// One the agent is offered, as `roundhouse agents` lists them, or a full model ID. Leave it
        /// out for what the agent starts a chat with.
        #[arg(long, value_parser = model())]
        model: Option<ModelName>,
        /// plan, or bypassPermissions for full access, which is what leaving it out gives.
        #[arg(long, value_parser = mode())]
        permission_mode: Option<ModeName>,
        /// How hard the agent thinks. Leave it out for what the agent starts a chat with.
        #[arg(long, value_parser = effort())]
        effort: Option<Effort>,
    },
    List {
        workspace: String,
    },
    /// Change the model, approval mode or effort, on the running agent too if there is one.
    Set {
        session: String,
        #[arg(long, value_parser = model())]
        model: Option<ModelName>,
        /// plan, or bypassPermissions for full access.
        #[arg(long, value_parser = mode())]
        permission_mode: Option<ModeName>,
        #[arg(long, value_parser = effort())]
        effort: Option<Effort>,
    },
    /// Stop a session's agent and hide it. The history stays, and a session nothing was sent in is deleted.
    Close {
        session: String,
    },
    Reopen {
        session: String,
    },
    /// Change what it's called.
    Rename {
        session: String,
        title: String,
    },
}

fn seq() -> impl TypedValueParser<Value = Seq> {
    clap::value_parser!(u64).map(Seq::new)
}

/// Refuses `default`, which would leave the choice to the agent's CLI.
fn model() -> impl TypedValueParser<Value = ModelName> {
    clap::builder::StringValueParser::new().try_map(ModelName::try_from)
}

fn mode() -> impl TypedValueParser<Value = ModeName> {
    PossibleValuesParser::new(ModeName::ALL.map(ModeName::as_str))
        .try_map(|name| ModeName::parse(&name).ok_or("not a mode a chat can be given"))
}

/// Takes a level added since this build too.
fn effort() -> impl TypedValueParser<Value = Effort> {
    clap::builder::StringValueParser::new().try_map(|name| Effort::parse(&name).ok_or("not a level of effort"))
}

#[derive(Subcommand)]
pub(crate) enum DeviceCmd {
    Pair,
    List,
    Revoke { device: String },
}

fn agent_kind() -> impl TypedValueParser<Value = AgentKind> {
    PossibleValuesParser::new(AgentKind::ALL.map(AgentKind::as_str))
        .try_map(|name| AgentKind::parse(&name).ok_or("not an agent kind"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn from_takes_a_seq_as_it_s_printed_and_is_the_first_when_left_out() {
        let from = |args: &[&str]| {
            let Cmd::Attach { from, .. } = Args::try_parse_from(args).unwrap().command else { panic!("not attach") };
            from
        };
        let printed = Seq::new(7).to_string();

        assert_eq!(from(&["roundhouse", "attach", "s", "--from", &printed]), Seq::new(7));
        assert_eq!(from(&["roundhouse", "attach", "s"]), Seq::FIRST);
    }

    /// `hub install` runs each of these as the hub's user, and a hub updating itself runs `hub place`, each of the
    /// build being put in place.
    #[test]
    fn what_an_installer_runs_of_the_build_it_installs_stays_that_build_s() {
        let acts = |typed: &[&str]| Args::try_parse_from(typed).unwrap().command.acts();

        for of_this_build in [&["running"][..], &["place"], &["stop"], &["auto-update", "false"]] {
            let typed = [&["roundhouse", "hub"][..], of_this_build].concat();
            assert_eq!(acts(&typed), Acts::AsThisBuild, "hub {of_this_build:?}");
        }
        assert_eq!(acts(&["roundhouse", "hub", "install", "--user", "agent"]), Acts::ForAnother);
        assert_eq!(acts(&["roundhouse", "hub", "uninstall"]), Acts::ForAnother);
        for of_the_hubs in [&["hub", "status"][..], &["hub", "update"], &["device", "pair"], &["agents"]] {
            let typed = [&["roundhouse"][..], of_the_hubs].concat();
            assert_eq!(acts(&typed), Acts::AsTheHubsBuild, "{of_the_hubs:?}");
        }
    }

    #[test]
    fn hub_install_changes_whether_the_hub_updates_itself_only_where_it_s_told_to() {
        let auto_update = |typed: &[&str]| {
            let typed = [&["roundhouse", "hub", "install"][..], typed].concat();
            let Cmd::Hub(HubCmd::Install { auto_update, .. }) = Args::try_parse_from(typed).unwrap().command else {
                panic!("not hub install")
            };
            auto_update
        };

        assert_eq!(auto_update(&["--auto-update=false"]), Some(false));
        assert_eq!(auto_update(&["--auto-update", "true"]), Some(true));
        assert_eq!(auto_update(&["--user", "agent"]), None);
    }

    #[test]
    fn hub_place_takes_no_arguments() {
        let parsed = Args::try_parse_from(["roundhouse", "hub", "place"]).unwrap();

        assert!(matches!(parsed.command, Cmd::Hub(HubCmd::Place)));
    }

    #[test]
    fn session_new_accepts_every_known_agent_kind() {
        for kind in AgentKind::ALL {
            let parsed = Args::try_parse_from(["roundhouse", "session", "new", "w", "--agent", kind.as_str()]).unwrap();
            let Cmd::Session(SessionCmd::New { agent, .. }) = parsed.command else { panic!("not session new") };
            assert_eq!(agent, Some(kind));
        }
    }
}
