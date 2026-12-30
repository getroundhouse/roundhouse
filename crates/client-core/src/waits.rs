use protocol::model::{
    CheckState, FollowEnd, FollowUntil, PrState, PullRequest, PullRequestFollow, Standing, WaitRead, Watching,
};

use crate::standing;

/// Follows "Waiting on" or "Waited on", as in "#7, #8 for required checks" or "#7's checks".
pub fn watched(watching: &Watching) -> String {
    match watching {
        Watching::PullRequests { numbers, until } => format!("{} {}", numbers_of(numbers), until_what(*until)),
        Watching::Branch { number, until } => match until {
            FollowUntil::Checks | FollowUntil::RequiredChecks | FollowUntil::AllChecks => format!("#{number}'s checks"),
            FollowUntil::Done | FollowUntil::Merged | FollowUntil::Unknown => format!("#{number}"),
        },
        Watching::Unknown => "a pull request".to_string(),
    }
}

/// A wait until checks counts only the checks it goes by, since the bar counts every check. A wait until a merge says
/// where its pull request stands instead, since in the merge queue its checks run on the queue's commit.
pub fn waiting(wait: &PullRequestFollow, read: Option<&WaitRead>) -> String {
    let watching = watches(wait, read);
    let what = watched(&watching);
    let Some(read) = read else { return format!("Waiting on {what}") };
    if read.read_error.is_some() {
        return format!("Waiting on {what} \u{b7} couldn't refresh GitHub");
    }
    // An update can empty what an older hub kept of it, leaving nothing to count until it's read again.
    if read.pull_requests.is_empty() {
        return format!("Waiting on {what}");
    }
    match (wait.until, progress(wait.until, &read.pull_requests)) {
        (_, None) => format!("Waiting on {what}"),
        (FollowUntil::RequiredChecks | FollowUntil::AllChecks | FollowUntil::Checks, Some(progress)) => {
            format!("Waiting on {} \u{b7} {progress}", numbers_of(&watching_numbers(&watching)))
        }
        (FollowUntil::Merged | FollowUntil::Done | FollowUntil::Unknown, Some(stands)) => {
            format!("Waiting on {what} \u{b7} {stands}")
        }
    }
}

/// How far `pull_requests` have got toward `until`: how many of the checks it goes by are still running, or until a
/// merge, where the one holding it stands. `None` where the bar would only say to see it on GitHub.
pub fn progress(until: FollowUntil, pull_requests: &[PullRequest]) -> Option<String> {
    match until {
        FollowUntil::RequiredChecks => Some(running(pull_requests, true, "required check")),
        FollowUntil::AllChecks | FollowUntil::Checks => Some(running(pull_requests, false, "check")),
        FollowUntil::Merged | FollowUntil::Done | FollowUntil::Unknown => holding(pull_requests),
    }
}

/// Those in `read`'s scope, which takes in the ones below them in their stacks. An open wait's record keeps none of
/// what it read, so without `read` it names only those it was asked about.
fn watches(wait: &PullRequestFollow, read: Option<&WaitRead>) -> Watching {
    let scope = read.map(|read| &read.pull_requests).filter(|scope| !scope.is_empty());
    match (wait.watching(), scope) {
        (Watching::PullRequests { until, .. }, Some(scope)) => {
            Watching::PullRequests { numbers: scope.iter().map(|row| row.number.get()).collect(), until }
        }
        (watching, _) => watching,
    }
}

fn watching_numbers(watching: &Watching) -> Vec<u64> {
    match watching {
        Watching::PullRequests { numbers, .. } => numbers.clone(),
        Watching::Branch { number, .. } => vec![*number],
        Watching::Unknown => Vec::new(),
    }
}

fn running(pull_requests: &[PullRequest], required_only: bool, check: &str) -> String {
    let running = pull_requests
        .iter()
        .filter(|row| row.said().state == PrState::Open)
        .filter_map(PullRequest::checks_said)
        .flat_map(|checks| &checks.checks)
        .filter(|check| {
            (!required_only || check.required) && matches!(check.state, CheckState::Pending | CheckState::Unknown)
        })
        .count();
    if running == 1 {
        format!("1 {check} running")
    } else {
        format!("{} {check}s running", written_counts::whole(running))
    }
}

/// The lowest open PR in its stack. `None` where the bar would only say to see it on GitHub.
fn holding(pull_requests: &[PullRequest]) -> Option<String> {
    let open: Vec<_> = pull_requests.iter().filter(|row| row.said().state == PrState::Open).collect();
    let waits_on_another = |row: &PullRequest| {
        (row.stack_said().iter().flat_map(|stack| &stack.dependencies))
            .any(|below| open.iter().any(|other| other.number == *below))
    };
    let pr = open.iter().find(|row| !waits_on_another(row)).or(open.first())?;
    let stands = match Standing::on_github_alone(pr.said(), pr.checks_said()) {
        Standing::NoPullRequest | Standing::Merged | Standing::Closed | Standing::Unknown => return None,
        standing @ (Standing::Queued(_)
        | Standing::Uncommitted(_)
        | Standing::Diverged
        | Standing::Behind(_)
        | Standing::Unpushed(_)
        | Standing::Conflicts
        | Standing::ChangesRequested
        | Standing::Draft
        | Standing::ChecksFailed(_)
        | Standing::ChecksRunning(_)
        | Standing::Reading
        | Standing::ReviewRequired
        | Standing::Blocked
        | Standing::Checking
        | Standing::Ready) => standing::title(standing, Some(pr.said().base_branch.as_str())),
    };
    Some(if pull_requests.len() > 1 { format!("#{}: {stands}", pr.number.get()) } else { stands })
}

fn numbers_of(numbers: &[u64]) -> String {
    numbers.iter().map(|number| format!("#{number}")).collect::<Vec<_>>().join(", ")
}

fn until_what(until: FollowUntil) -> &'static str {
    match until {
        FollowUntil::RequiredChecks => "for required checks",
        FollowUntil::AllChecks | FollowUntil::Checks => "for checks",
        FollowUntil::Merged | FollowUntil::Done | FollowUntil::Unknown => "to merge",
    }
}

pub fn why_it_ended(how: FollowEnd) -> &'static str {
    match how {
        FollowEnd::Merged => "Merged",
        FollowEnd::PartiallyCompleted => "Some pull requests closed without merging",
        FollowEnd::Closed => "Closed without merging",
        FollowEnd::Conflicts => "Conflicts with its base",
        FollowEnd::ChecksFailed => "A check failed",
        FollowEnd::ChangesRequested => "Changes requested",
        FollowEnd::LeftQueue => "Left the merge queue",
        FollowEnd::Draft => "It's a draft",
        FollowEnd::ChecksPassed => "Checks passed",
        FollowEnd::NoPullRequest => "No pull request",
        FollowEnd::StackChanged => "Its stack changed",
        FollowEnd::NeedsRebase => "Needs a rebase",
        FollowEnd::TimedOut => "Timed out",
        FollowEnd::Unavailable => "GitHub unavailable",
        FollowEnd::Cancelled => "Called off",
        FollowEnd::CalledOffByPerson => "Stopped",
        FollowEnd::Replaced => "Replaced by another wait",
        // Follows of chats and workspace starts never report their ends through a task.
        FollowEnd::PromptTaken
        | FollowEnd::PromptNotTaken
        | FollowEnd::ChatClosed
        | FollowEnd::WorkspaceArchived
        | FollowEnd::NotMade
        | FollowEnd::Unknown => "Ended",
    }
}

#[cfg(test)]
mod tests {
    use protocol::fixtures::{pull_request, pull_request_wait, pull_requests_of};
    use protocol::model::{
        CheckState, FollowUntil, PrState, PullRequest, PullRequestFollow, PullRequestNumber, QueueState, Review,
        WaitRead, Watching,
    };

    use super::{waiting, watched};

    /// `w1` as its record keeps it, which is none of what it read.
    fn recorded() -> PullRequestFollow {
        let mut wait = pull_requests_of(&pull_request_wait("w1")).clone();
        if let Some(watch) = wait.watch.as_mut() {
            **watch = watch.recorded();
        }
        wait
    }

    fn read(pull_requests: Vec<PullRequest>) -> WaitRead {
        WaitRead { pull_requests, observed_at_ms: 1, read_error: None, last_attempt_at_ms: 1, affected: Vec::new() }
    }

    fn line(until: FollowUntil, read: &WaitRead) -> String {
        waiting(&PullRequestFollow { until, ..recorded() }, Some(read))
    }

    fn passed(pr: &mut PullRequest) {
        for check in &mut pr.checks.as_mut().unwrap().said.checks {
            check.state = CheckState::Passed;
        }
    }

    #[test]
    fn a_wait_says_which_pull_requests_it_watches_and_until_what() {
        let asked = |until| Watching::PullRequests { numbers: vec![6, 7], until };
        let branch = |until| Watching::Branch { number: 7, until };

        assert_eq!(watched(&asked(FollowUntil::RequiredChecks)), "#6, #7 for required checks");
        assert_eq!(watched(&asked(FollowUntil::AllChecks)), "#6, #7 for checks");
        assert_eq!(watched(&asked(FollowUntil::Merged)), "#6, #7 to merge");
        assert_eq!(watched(&branch(FollowUntil::Checks)), "#7's checks");
        assert_eq!(watched(&branch(FollowUntil::Done)), "#7");
        assert_eq!(watched(&Watching::Unknown), "a pull request", "one a newer hub knows");
    }

    #[test]
    fn a_waits_line_says_its_count_or_where_its_pull_request_stands() {
        let with = |until, change: fn(&mut PullRequest)| {
            let mut seventh = pull_request(7);
            change(&mut seventh);
            line(until, &read(vec![seventh]))
        };

        assert_eq!(with(FollowUntil::RequiredChecks, |_| {}), "Waiting on #7 \u{b7} 1 required check running");
        assert_eq!(with(FollowUntil::AllChecks, |_| {}), "Waiting on #7 \u{b7} 1 check running");
        assert_eq!(with(FollowUntil::Merged, |_| {}), "Waiting on #7 to merge \u{b7} 1 check running");
        let queued = |pr: &mut PullRequest| {
            passed(pr);
            pr.summary.said.queue = Some(QueueState::AwaitingChecks);
        };
        assert_eq!(with(FollowUntil::Merged, queued), "Waiting on #7 to merge \u{b7} Running checks in the queue");
        let ready = |pr: &mut PullRequest| passed(pr);
        assert_eq!(with(FollowUntil::Merged, ready), "Waiting on #7 to merge \u{b7} Ready to merge");
        let unknown = |pr: &mut PullRequest| pr.summary.said.state = PrState::Unknown;
        assert_eq!(with(FollowUntil::Merged, unknown), "Waiting on #7 to merge", "nothing but to see it on GitHub");
    }

    #[test]
    fn a_wait_until_a_stack_merges_names_the_pull_request_holding_it() {
        let mut seventh = pull_request(7);
        seventh.stack.as_mut().unwrap().said.dependencies = vec![PullRequestNumber::try_from(6).unwrap()];
        let mut lower = pull_request(6);
        passed(&mut lower);
        lower.summary.said.review = Review::Required;
        let mut stack = read(vec![seventh, lower]);

        assert_eq!(line(FollowUntil::Merged, &stack), "Waiting on #7, #6 to merge \u{b7} #6: Review required");
        stack.pull_requests[1].summary.said.state = PrState::Merged;
        let merged = line(FollowUntil::Merged, &stack);
        assert_eq!(merged, "Waiting on #7, #6 to merge \u{b7} #7: 1 check running", "once #6 has merged");
    }

    #[test]
    fn a_wait_with_no_reading_says_only_what_it_waits_on() {
        let wait = PullRequestFollow { watch: None, until: FollowUntil::Checks, ..recorded() };

        assert_eq!(waiting(&wait, None), "Waiting on #7's checks");
        assert_eq!(waiting(&PullRequestFollow { until: FollowUntil::Done, ..wait }, None), "Waiting on #7");
    }

    #[test]
    fn a_wait_not_read_since_an_update_says_what_it_was_asked_about() {
        assert_eq!(line(FollowUntil::RequiredChecks, &read(Vec::new())), "Waiting on #7 for required checks");
    }

    #[test]
    fn a_wait_that_couldnt_read_github_says_so() {
        let failed = WaitRead { read_error: Some("offline".into()), ..read(vec![pull_request(7)]) };

        assert_eq!(
            line(FollowUntil::RequiredChecks, &failed),
            "Waiting on #7 for required checks \u{b7} couldn't refresh GitHub"
        );
    }
}
