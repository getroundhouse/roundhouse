//! What following and stopping say back to the agent.

use protocol::link::Link;
use protocol::model::{Follow, FollowEnd, FollowNews, FollowOf, FollowUntil, PullRequestNumber};
use protocol::worker::FollowAnswer;

use crate::tools::mcp::Called;
use crate::tools::pull_requests::describe;

/// What it follows and until what, with its link, or the `until` it had if the chat was already following them, and
/// that it covers what's pushed to them. Then the problems its pull requests have, which it tells only if they clear
/// and come back, and where they stand. Or, for one that has stopped, how.
pub(super) fn started(FollowAnswer { follow, already, earlier }: &FollowAnswer) -> Called {
    let link = Link::Follow(follow.id.clone());
    // Only pull requests are asked for.
    let FollowOf::PullRequests(of) = &follow.of else {
        return Called::failed(format!("Roundhouse started {link}, which isn't of pull requests."));
    };
    let asked = of.followed();
    let Some(watch) = &of.watch else {
        return Called::failed(format!(
            "Roundhouse started {link} without reading {}.",
            PullRequestNumber::named(&asked)
        ));
    };
    let listed = describe(&watch.snapshot);
    if follow.ended.is_some() {
        let stopped = format!("It has stopped following {}.{}", PullRequestNumber::named(&asked), how(follow));
        return Called::text(format!("{stopped}\n\nAs Roundhouse read them:\n{listed}"));
    }
    let below: Vec<PullRequestNumber> = watch.numbers().into_iter().filter(|number| !asked.contains(number)).collect();
    let followed = match below.as_slice() {
        [] => PullRequestNumber::named(&asked),
        below => {
            format!("{} and {} below in its stack", PullRequestNumber::named(&asked), PullRequestNumber::named(below))
        }
    };
    let how_many = asked.len() + below.len();
    let now = until(of.until, how_many);
    let following = match earlier {
        None => format!("Now following {followed} until {now}: {link}."),
        Some(earlier) if *earlier == of.until => {
            format!("You were already following {followed} until {now}: {link}. Nothing changed.")
        }
        Some(earlier) => format!(
            "You were already following {followed} until {}: {link}. It now follows until {now}.",
            until(*earlier, how_many)
        ),
    };
    let them = if how_many == 1 { "it" } else { "them" };
    let mut said = vec![format!(
        "{following} Until it ends, it covers whatever you push to {followed}, so you don't need another follow of \
         {them}. To end it early, give stop_following its link."
    )];
    if !already.is_empty() {
        let problems: Vec<String> = already.iter().map(FollowNews::said).collect();
        said.push(format!(
            "Problems they have, which Roundhouse tells you of only if they clear and come back:\n{}",
            problems.join("\n")
        ));
    }
    said.push(format!("Where {followed} stood just now:\n{listed}"));
    Called::text(said.join("\n\n"))
}

/// The agent hears nothing more of it.
pub(super) fn stopped(follow: &Follow) -> Called {
    let link = Link::Follow(follow.id.clone());
    let followed = match &follow.of {
        FollowOf::PullRequests(of) => PullRequestNumber::named(&of.followed()),
        FollowOf::Start { workspace } => format!("the start of {}", Link::Workspace(workspace.clone())),
        // One of a kind this build doesn't know, which only its link names.
        FollowOf::Unknown => {
            return match follow.ended {
                Some(_) => Called::text(format!("Stopped following {link}.")),
                None => Called::failed(format!("Roundhouse didn't stop {link}.")),
            };
        }
    };
    match follow.ended {
        Some(ended) if ended.how == FollowEnd::Cancelled => {
            Called::text(format!("Stopped following {followed}: {link}."))
        }
        Some(_) => Called::text(format!("{link} had already stopped following {followed}.{}", how(follow))),
        None => Called::failed(format!("Roundhouse didn't stop {link}.")),
    }
}

/// How it ended, as Roundhouse tells of an end, after a space. Nothing for an end it tells nothing of, such as one the
/// agent asked for, which it knows.
fn how(follow: &Follow) -> String {
    FollowNews::of_end(follow).map_or_else(String::new, |news| format!(" {}.", news.said()))
}

fn until(until: FollowUntil, how_many: usize) -> &'static str {
    let one = how_many == 1;
    match until {
        FollowUntil::RequiredChecks if one => "its required checks pass",
        FollowUntil::RequiredChecks => "their required checks pass",
        FollowUntil::AllChecks if one => "all its checks pass",
        FollowUntil::AllChecks => "all their checks pass",
        FollowUntil::Merged if one => "it merges",
        FollowUntil::Merged => "they all merge",
        FollowUntil::Checks => "its checks pass",
        FollowUntil::Done | FollowUntil::Unknown => "it's done",
    }
}
