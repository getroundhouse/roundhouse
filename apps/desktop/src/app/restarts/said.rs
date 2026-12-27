use protocol::client::HubStatus;

fn counted(n: usize, what: &str) -> Option<String> {
    match n {
        0 => None,
        1 => Some(format!("1 {what}")),
        n => Some(format!("{n} {what}s")),
    }
}

/// It doesn't say which, since there can be several kinds.
pub(in super::super) fn unsent_note(chats: usize, comments: usize, going: &str) -> Option<String> {
    let unsent = match (counted(chats, "chat"), counted(comments, "comment")) {
        (None, None) => return None,
        (Some(both), None) | (None, Some(both)) => both,
        (Some(chats), Some(comments)) => format!("{chats} and {comments}"),
    };
    Some(format!("Something in {unsent} hasn't been sent, and {going} loses it."))
}

/// A terminal's shell runs in its workspace's worker, as an agent does, so stopping one stops the other.
fn running(status: &HubStatus) -> Option<String> {
    let count = |n: u32| usize::try_from(n).unwrap_or(usize::MAX);
    let running = [
        (status.running_sessions, "agent"),
        (status.running_setups, "setup script"),
        (status.open_terminals, "terminal"),
    ];
    let running: Vec<String> = running.into_iter().filter_map(|(n, what)| counted(count(n), what)).collect();
    match running.as_slice() {
        [] => None,
        [one] => Some(format!("the {one}")),
        [rest @ .., last] => Some(format!("the {} and {last}", rest.join(", "))),
    }
}

fn picks_up(status: &HubStatus) -> &'static str {
    match status.running_sessions {
        0 => "",
        1 => " The agent picks up its conversation at its next prompt.",
        _ => " Each agent picks up its conversation at its next prompt.",
    }
}

pub(in super::super) fn stopping_note(status: &HubStatus) -> Option<String> {
    running(status).map(|running| format!("This stops {running} running on it.{}", picks_up(status)))
}

pub(in super::super) fn left_running_note(status: &HubStatus) -> String {
    if crate::permissions::HAS_PERMISSIONS {
        let work = match (status.running_sessions, status.running_setups, status.open_terminals) {
            (1, 0, 0) => "your agent".to_owned(),
            (agents, 0, 0) if agents > 1 => format!("your {agents} agents"),
            _ => {
                return match running(status) {
                    Some(work) => format!("This Mac’s hub will keep {work} running after you quit."),
                    None => "This Mac’s hub will keep running in the background after you quit.".into(),
                };
            }
        };
        return format!("This Mac’s hub will keep {work} running in the background after you quit.");
    }
    let hub = format!("{}'s hub", crate::names::THIS_MACHINE);
    match running(status) {
        None => format!("{hub} keeps running unless you stop it too."),
        Some(running) => format!("{hub} keeps {running} running unless you stop it too."),
    }
}

pub(super) fn finish_question(status: &HubStatus) -> String {
    match running(status) {
        None if status.is_idle() => {
            "The hub is still restarting. Stopping it now can interrupt work still under way.".into()
        }
        None => "Nothing is running on the previous version, but something is still under way on it, such as \
                 creating or archiving a workspace. Restarting now cuts that off."
            .to_string(),
        Some(running) => format!("This stops {running} still running on the previous version.{}", picks_up(status)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restarting_says_how_much_it_would_lose() {
        assert_eq!(unsent_note(0, 0, "restarting"), None);
        assert_eq!(
            unsent_note(1, 0, "restarting").unwrap(),
            "Something in 1 chat hasn't been sent, and restarting loses it."
        );
        assert_eq!(
            unsent_note(0, 1, "restarting").unwrap(),
            "Something in 1 comment hasn't been sent, and restarting loses it."
        );
        assert_eq!(
            unsent_note(2, 1, "restarting").unwrap(),
            "Something in 2 chats and 1 comment hasn't been sent, and restarting loses it."
        );
    }

    fn running_on(agents: u32, setups: u32) -> HubStatus {
        HubStatus {
            pid: 1,
            hub_version: "older".to_string(),
            protocol_version: protocol::client::CLIENT_PROTOCOL_VERSION,
            started_at_ms: 0,
            workers: agents,
            running_sessions: agents,
            clients: 1,
            on_demand: true,
            started_by: None,
            build_number: Some(1),
            running_setups: setups,
            requests: 1,
            keeping_awake: false,
            keeps_workers: true,
            oldest_protocol_version: None,
            oldest_running_worker_protocol: None,
            open_terminals: 0,
        }
    }

    #[test]
    fn stopping_or_leaving_the_hub_says_what_runs_on_it() {
        assert_eq!(stopping_note(&running_on(0, 0)), None);
        assert_eq!(
            stopping_note(&running_on(2, 1)).unwrap(),
            "This stops the 2 agents and 1 setup script running on it. Each agent picks up its conversation at its \
             next prompt."
        );
        if crate::permissions::HAS_PERMISSIONS {
            assert_eq!(
                left_running_note(&running_on(1, 0)),
                "This Mac’s hub will keep your agent running in the background after you quit."
            );
            assert!(left_running_note(&running_on(2, 1)).contains("2 agents and 1 setup script"));
            return;
        }
        let machine = crate::names::THIS_MACHINE;
        assert_eq!(
            left_running_note(&running_on(0, 0)),
            format!("{machine}'s hub keeps running unless you stop it too.")
        );
        assert_eq!(
            left_running_note(&running_on(1, 0)),
            format!("{machine}'s hub keeps the 1 agent running unless you stop it too.")
        );
    }

    #[test]
    fn finishing_an_update_says_what_would_stop() {
        assert_eq!(
            finish_question(&HubStatus { requests: 0, ..running_on(0, 0) }),
            "The hub is still restarting. Stopping it now can interrupt work still under way."
        );
        assert_eq!(
            finish_question(&running_on(0, 0)),
            "Nothing is running on the previous version, but something is still under way on it, such as creating \
             or archiving a workspace. Restarting now cuts that off."
        );
        assert_eq!(
            finish_question(&running_on(2, 1)),
            "This stops the 2 agents and 1 setup script still running on the previous version. Each agent picks up \
             its conversation at its next prompt."
        );
    }
}
