use anyhow::Context;
use client_core::records::{HubRecords, Snapshot};
use client_core::{Approval, Connection, ControlConnection, FileToSend, Introduction, Written};
use local_hub::service::{self, Definition, Manager};
use local_hub::{ConnectError, Daemon, Starting};
use protocol::capability::approvals::Decision;
use protocol::client::agent::PromptSent;
use protocol::client::{HubStart, HubStatus};
use protocol::event::SessionEvent;
use protocol::model::{ApprovalId, Records, RepoOrigin, Session};
use protocol::paths::Paths;
use protocol::prompt::Prompt;
use protocol::versions::Versions;

use crate::agents::print_agents;
use crate::args::{Acts, Args, Cmd, HubCmd, RepoCmd};
use crate::hubs_build;
use crate::session::{find_session, follow, print_log, session_command};
use crate::whose_hub::{self, Typed};
use crate::workspace::workspace_command;

/// Before starting a missing hub, check whether this machine's service belongs to someone else.
fn connect(paths: &Paths, control: ControlConnection, starting: Starting) -> anyhow::Result<Connection> {
    let cli = Introduction { control, .."cli".into() };
    let daemon = Daemon::find(crate::BUILD).context("finding the daemon next to this binary")?;
    match local_hub::connect(paths, &daemon, cli.clone(), Starting::Never) {
        Err(ConnectError::NoneStarted) if starting == Starting::IfNoneRuns => {}
        connected => return connected.context("connecting to the hub"),
    }
    if let Some(served) = whose_hub::anothers_service(paths)? {
        anyhow::bail!(whose_hub::anothers_hub(&served, &Typed::here(), whose_hub::by_sudo().as_deref()));
    }
    local_hub::connect_or_start(paths, &daemon, cli).context("connecting to the hub")
}

/// `typed` is what was typed as this build takes it. What it can't take, the build its caller's hub is on may, as a
/// command added since this build, so that build is handed it, and answers `--help` and `--version` as itself. This
/// build says why it can't only where there's no such build.
pub(crate) fn run(typed: Result<Args, clap::Error>) -> anyhow::Result<()> {
    let paths = protocol::paths::resolve(|name| std::env::var(name).ok()).map_err(anyhow::Error::msg);
    let args = match typed {
        Ok(args) => args,
        Err(not_taken) => {
            if let Ok(paths) = &paths {
                hubs_build::hand_over(paths)?;
            }
            not_taken.exit()
        }
    };
    // Its caller's own paths, or why they have none, which only a command that looks for them says. A command for
    // another user's hub looks for none of its caller's paths. So it runs where they have no home named, as root has
    // none where a machine's service manager runs a script.
    let own = match args.command.acts() {
        Acts::ForAnother => paths,
        Acts::AsThisBuild => paths.and_then(owned),
        Acts::AsTheHubsBuild => paths.and_then(owned).and_then(|paths| {
            hubs_build::hand_over(&paths)?;
            Ok(paths)
        }),
    };
    // Don't start a hub just to report that none is running, or to stop it.
    if let Cmd::Hub(command) = &args.command {
        return hub_command(own, command);
    }
    client_command(&connect(&own?, args.command.control(), Starting::IfNoneRuns)?, args.command)
}

fn owned(paths: Paths) -> anyhow::Result<Paths> {
    whose_hub::check_owner(&paths, &Typed::here())?;
    Ok(paths)
}

fn client_command(client: &Connection, command: Cmd) -> anyhow::Result<()> {
    match command {
        Cmd::Hub(_) => unreachable!("run without a client"),
        Cmd::Repo(command) => repo_command(client, command)?,
        Cmd::Workspace(command) => workspace_command(client, command)?,
        Cmd::Session(command) => session_command(client, command)?,
        Cmd::Agents => print_agents(client)?,
        Cmd::Device(command) => crate::device::device_command(client, command)?,
        Cmd::Send { session, prompt, no_follow, client_msg_id, attach } => {
            let session = find_session(client, &session)?;
            let files = attach.iter().map(|path| FileToSend::read(path)).collect::<Result<Vec<_>, _>>()?;
            // Generated here rather than left to the hub, so a retry of this exact send is safe.
            let msg_id = client_msg_id.unwrap_or_else(client_core::new_message_id);
            let written = Written { client_msg_id: msg_id, prompt: Prompt::carrying(prompt, files) };
            let from = match client.send_prompt(&session.id, &written)? {
                PromptSent::Recorded { seq, duplicate } => {
                    if duplicate {
                        eprintln!("(already recorded as event {seq})");
                    }
                    seq
                }
                PromptSent::Queued { session: queued } => {
                    eprintln!("(queued until the agent's turn ends)");
                    queued.last_seq.next()
                }
                PromptSent::Unknown => anyhow::bail!("the hub answered in a form this client doesn't know"),
            };
            if !no_follow {
                follow(client, &session.id, from, true, false)?;
            }
        }
        Cmd::Attach { session, from, until_idle, json } => {
            let session = find_session(client, &session)?;
            follow(client, &session.id, from, until_idle, json)?;
        }
        Cmd::Log { session, from, limit, raw } => print_log(client, &session, from, limit, raw)?,
        Cmd::Approve { session, approval_id, deny } => {
            let session = find_session(client, &session)?;
            let decision = approving(client, &session, &approval_id, deny)?;
            client.session_decide(&session.id, &approval_id, decision)?;
        }
        Cmd::Answer { session, approval_id, question, answer } => {
            let session = find_session(client, &session)?;
            let asked = waiting(client, &session, &approval_id)?;
            let approval = Approval::of(&asked.body).context("not a request")?;
            let decision = approval
                .answered_in_words(&question, &answer)
                .with_context(|| format!("approval {approval_id} asks no question {question:?}"))?;
            client.session_decide(&session.id, &approval_id, decision)?;
        }
        Cmd::Cancel { session } => {
            let session = find_session(client, &session)?;
            client.session_cancel(&session.id)?;
        }
        Cmd::Compact { session, keep } => {
            let session = find_session(client, &session)?;
            client.session_compact(&session.id, keep.as_deref())?;
        }
    }
    Ok(())
}

fn waiting(client: &Connection, session: &Session, approval: &ApprovalId) -> anyhow::Result<SessionEvent> {
    client.waiting_request(session, approval)?.with_context(|| format!("no approval {approval} is waiting"))
}

fn approving(
    client: &Connection,
    session: &Session,
    approval: &ApprovalId,
    deny: Option<String>,
) -> anyhow::Result<Decision> {
    let asked = waiting(client, session, approval)?;
    let request = Approval::of(&asked.body).context("not a request")?;
    if request.questions().is_some() {
        anyhow::bail!("approval {approval} asks questions: answer them with answer");
    }
    if deny.is_some() {
        return Ok(request.refuse(deny));
    }
    request.approve().with_context(|| format!("approval {approval} asks for more than a yes"))
}

fn repo_command(client: &Connection, command: RepoCmd) -> anyhow::Result<()> {
    match command {
        RepoCmd::Add { path } => {
            let absolute = std::path::absolute(&path).with_context(|| format!("resolving {path}"))?;
            let repo = client.repo_add(&absolute.to_string_lossy())?;
            println!("{}  {}", repo.name, place(&repo.origin));
        }
        RepoCmd::List => {
            let listed = client.call(protocol::client::records::ProjectList)?;
            for project in &listed.projects {
                let repos = listed.repositories.iter().filter(|r| r.project_id == project.id).collect::<Vec<_>>();
                let id = short(project.id.as_str());
                if repos.len() < 2 {
                    println!("{}  {}  {}", id, project.name, place(&project.origin));
                } else {
                    println!("{}  {}", id, project.name);
                    for repo in repos {
                        println!("  {}  {}  {}", short(repo.id.as_str()), repo.name, place(&repo.origin));
                    }
                }
            }
        }
    }
    Ok(())
}

fn place(origin: &RepoOrigin) -> String {
    match origin {
        RepoOrigin::Checkout { path } | RepoOrigin::Linked { path, .. } => path.clone(),
        RepoOrigin::Remote { url } => url.to_string(),
        RepoOrigin::Unknown => "somewhere this build can't say".to_owned(),
    }
}

/// `own` is the caller's paths, or why they have none, for each command that acts on their hub to ask for.
fn hub_command(own: anyhow::Result<Paths>, command: &HubCmd) -> anyhow::Result<()> {
    match command {
        HubCmd::Status => admin_command(&own?, Admin::Status),
        HubCmd::Stop => admin_command(&own?, Admin::Stop),
        HubCmd::Update => admin_command(&own?, Admin::Update),
        HubCmd::Install { user, auto_update } => crate::service::install(user.as_deref(), *auto_update),
        HubCmd::Uninstall => crate::service::uninstall(),
        HubCmd::Place => crate::service::place(&own?),
        HubCmd::Running => crate::service::print_running(&own?),
        HubCmd::AutoUpdate { on } => crate::service::print_auto_update(&own?, *on),
    }
}

#[derive(Clone, Copy)]
enum Admin {
    Status,
    Stop,
    Update,
}

/// Runs an admin command through [`local_hub::admin`], so these work on a hub of any version.
fn admin_command(paths: &Paths, command: Admin) -> anyhow::Result<()> {
    let hub = match local_hub::admin(paths) {
        Ok(hub) => hub,
        Err(client_core::ClientError::Io(e))
            if matches!(e.kind(), std::io::ErrorKind::NotFound | std::io::ErrorKind::ConnectionRefused) =>
        {
            println!("{}", no_hub(paths)?);
            return Ok(());
        }
        Err(e) => return Err(e).context("connecting to the hub"),
    };
    match command {
        Admin::Status => {
            let status = hub.status()?;
            println!(
                "pid {}  version {}  protocol {}  {} worker(s)  {} session(s) running, waits aside  {} client(s)  {}",
                status.pid,
                status.hub_version,
                status.protocol_version,
                status.workers,
                status.running_sessions,
                status.clients,
                started(status.start()),
            );
            if status.keeping_awake {
                println!("keeping this machine awake while there's work");
            }
            if status.hub_version != crate::BUILD.version() {
                println!("this client is version {}", crate::BUILD.version());
            }
            let speaks = Versions::from_hello(status.protocol_version, status.oldest_protocol_version);
            if !speaks.speaks(protocol::client::CLIENT_PROTOCOL_VERSION) {
                println!(
                    "this client speaks protocol {}, so it can only stop that hub",
                    protocol::client::CLIENT_PROTOCOL_VERSION
                );
            } else if status.start() == HubStart::AsService {
                // The service can exit between inspection and reading its offer.
                let client = connect(paths, ControlConnection::OnlyOnSix, Starting::Never)?;
                println!("{}", crate::updates::status(&client)?);
            }
        }
        Admin::Update => update_hub(paths, &hub.status()?)?,
        Admin::Stop => {
            // Asked first, since a hub that has stopped can't say.
            let status = hub.status()?;
            hub.stop()?;
            println!("{}", stopped(status.running_sessions));
            if status.start() == HubStart::AsService
                && let Some(manager) = Manager::THIS
            {
                println!("its service keeps it stopped until it's started again, with \"{}\"", manager.start_command());
            }
        }
    }
    Ok(())
}

fn no_hub(paths: &Paths) -> anyhow::Result<String> {
    if let Some(manager) = service::installed_for(Definition::of_this_machine().as_ref(), &paths.data_dir)? {
        return Ok(ConnectError::ServiceStopped(manager).to_string());
    }
    match whose_hub::anothers_service(paths)? {
        Some(served) => Ok(whose_hub::anothers_hub(&served, &Typed::here(), whose_hub::by_sudo().as_deref())),
        None => Ok("no hub is running".to_owned()),
    }
}

pub(crate) fn held(list: Records) -> Snapshot {
    let mut held = HubRecords::default();
    held.apply_list(list);
    held.snapshot()
}

fn started(start: HubStart) -> &'static str {
    match start {
        HubStart::ByHand => "started by hand",
        HubStart::OnDemand => "started on demand",
        HubStart::AsService => "installed as a service",
    }
}

fn update_hub(paths: &Paths, status: &HubStatus) -> anyhow::Result<()> {
    if status.start() != HubStart::AsService {
        println!("only a hub installed as a service updates from here, and this one was {}", started(status.start()));
        return Ok(());
    }
    println!("{}", crate::updates::update(&connect(paths, ControlConnection::Required, Starting::IfNoneRuns)?)?);
    Ok(())
}

/// `agents` leaves out one only waiting on its pull request, since the next hub keeps the wait.
fn stopped(agents: u32) -> String {
    match agents {
        0 => "hub stopped".to_string(),
        1 => "hub stopped, with the 1 agent at work on it, which picks up its conversation at its next prompt"
            .to_string(),
        n => format!(
            "hub stopped, with the {n} agents at work on it, which pick up their conversations at their next prompts"
        ),
    }
}

pub(crate) fn short(id: &str) -> &str {
    &id[..id.len().min(8)]
}

#[cfg(test)]
mod tests {
    use clap::Parser;
    use protocol::client::ClientRequest;
    use protocol::model::Level;

    use super::{Args, client_command, stopped};

    #[test]
    fn printing_json_only_reads_the_requested_session() {
        let hub = test_hub::TestHub::builder().runs_no_browser().build();
        let workspace = hub.workspace(&hub.project("example"), "parser");
        let (id, _) = test_hub::starts::delivered(&hub, &workspace);
        let six = hub.connect("cli").unwrap();
        let dual = hub.connector_with_seven()(&"cli".into()).unwrap();
        let (sent, calls) = std::sync::mpsc::channel();
        hub.wire().add_rule(move |request| {
            // A stop can arrive after the command has returned.
            if !matches!(request, ClientRequest::Subscribe(change) if change.start.is_empty()) {
                sent.send(request.clone()).unwrap();
            }
            None
        });

        for client in [&dual, &six] {
            let log = ["roundhouse", "log", id.as_str(), "--raw"];
            let attach = ["roundhouse", "attach", id.as_str(), "--json", "--until-idle"];
            for args in [&log[..], &attach] {
                client_command(client, Args::try_parse_from(args).unwrap().command).unwrap();
            }
        }

        let mut followed = Vec::new();
        for call in calls.try_iter() {
            match call {
                ClientRequest::SessionGet(get) => assert_eq!(get.id, id),
                ClientRequest::SessionRead(read) => assert_eq!(read.id, id),
                ClientRequest::Subscribe(change) => followed.extend(change.start.iter().map(|s| s.subject.level())),
                other => panic!("unexpected {other:?}"),
            }
        }
        assert_eq!(hub.asked().count("session_read"), 2);
        assert_eq!(followed, vec![Level::Session { id }; 2]);
    }

    #[test]
    fn stopping_the_hub_says_how_many_agents_it_stopped() {
        assert_eq!(stopped(0), "hub stopped");
        assert!(
            stopped(1).starts_with("hub stopped, with the 1 agent at work on it, which picks up"),
            "{}",
            stopped(1)
        );
        assert!(stopped(3).starts_with("hub stopped, with the 3 agents at work on it"), "{}", stopped(3));
    }
}
