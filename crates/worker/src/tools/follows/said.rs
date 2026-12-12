//! What following and stopping say back to the agent.

use protocol::link::Link;
use protocol::model::{Follow, FollowEnd, FollowNews, FollowUntil, PullRequestNumber};
use protocol::worker::FollowAnswer;

use crate::tools::mcp::Called;
use crate::tools::pull_requests::describe;

/// What it follows and until what, with its link, then the problems its pull requests have, which it tells only if
/// they clear and come back, and where they stand. Or, for one that has stopped, how.
pub(super) fn started(FollowAnswer { follow, already }: &FollowAnswer) -> Called {
    let link = Link::Follow(follow.id.clone());
    let asked = follow.followed();
    let Some(watch) = &follow.watch else {
        return Called::failed(format!(
            "Roundhouse started {link} without reading {}.",
            PullRequestNumber::named(&asked)
        ));
    };
    let read = format!("As Roundhouse read them:\n{}", describe(&watch.snapshot));
    if follow.ended.is_some() {
        let stopped = format!("It has stopped following {}.{}", PullRequestNumber::named(&asked), how(follow));
        return Called::text(format!("{stopped}\n\n{read}"));
    }
    let below: Vec<PullRequestNumber> = watch.numbers().into_iter().filter(|number| !asked.contains(number)).collect();
    let followed = match below.as_slice() {
        [] => PullRequestNumber::named(&asked),
        below => {
            format!("{} and {} below in its stack", PullRequestNumber::named(&asked), PullRequestNumber::named(below))
        }
    };
    let mut said = vec![format!(
        "Following {followed} until {}: {link}. Roundhouse tells you here, as a prompt, of each problem once and of its \
         stopping, so you may end your turn. To stop it, give stop_following that link.",
        until(follow.until, asked.len() + below.len()),
    )];
    if !already.is_empty() {
        let problems: Vec<String> = already.iter().map(FollowNews::said).collect();
        said.push(format!(
            "Problems they have, which Roundhouse tells you of only if they clear and come back:\n{}",
            problems.join("\n")
        ));
    }
    said.push(read);
    Called::text(said.join("\n\n"))
}

/// The agent hears nothing more of it.
pub(super) fn stopped(follow: &Follow) -> Called {
    let link = Link::Follow(follow.id.clone());
    let followed = PullRequestNumber::named(&follow.followed());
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
