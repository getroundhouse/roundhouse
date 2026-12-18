//! One with another `state` is dropped, so whoever sent it ends nothing. The browser isn't told they're signed in,
//! since only the hub can say that, once it has had tokens for the code.

use std::io;
use std::time::Duration;

use protocol::client::tool_sign_ins::{REDIRECT_PATH, ToolSignInReturned};

use super::page::State;
use crate::loopback::page::{Status, said};
use crate::loopback::{Answer, Asked, Bound, Listening};

const APPROVED: &str = include_str!("approved.html");

pub(super) enum Flow {
    Tools { issuer: Option<String> },
    Plan,
}

const NOT_APPROVED: &str = "You aren't signed in. Go back to Roundhouse, which says why.";
const LATE: &str = "Roundhouse has stopped waiting for this sign-in. Go back to Roundhouse to sign in again.";
const NOT_OURS: &str = "This isn't from the sign-in Roundhouse is waiting for. Go back to Roundhouse.";

/// What it hears is the whole query, for the hub to read.
pub(super) fn listen(
    bound: Bound,
    state: State,
    flow: Flow,
    limit: Duration,
) -> io::Result<Listening<ToolSignInReturned>> {
    bound.serve(move |asked| answer(asked, &state, &flow), limit)
}

fn answer(asked: &Asked, state: &State, flow: &Flow) -> Answer<ToolSignInReturned> {
    if asked.path != REDIRECT_PATH {
        return Answer::nothing_here();
    }
    if asked.query.value("state").as_deref() != Some(state.as_str()) {
        return Answer::Page(Status::BadRequest, said(NOT_OURS));
    }
    let approved = asked.query.value("code").is_some_and(|code| !code.trim().is_empty())
        && !asked.query.has("error")
        && (!asked.query.has("client_id") || asked.query.value("client_id").is_some());
    let taken = match flow {
        _ if !approved => said(NOT_APPROVED),
        Flow::Plan => said("Go back to Roundhouse, which is finishing the sign-in. You can close this page."),
        Flow::Tools { issuer } => {
            if asked.query.has("iss")
                && asked.query.value("iss").is_none_or(|iss| issuer.as_ref().is_some_and(|expected| *expected != iss))
            {
                said(NOT_APPROVED)
            } else {
                APPROVED.to_owned()
            }
        }
    };
    Answer::Heard { heard: ToolSignInReturned::new(asked.query.as_str()), taken, late: said(LATE) }
}

#[cfg(test)]
mod tests {
    use std::net::SocketAddr;

    use super::*;
    use crate::loopback::Ended;
    use crate::loopback::browsing::fetch;

    const NEVER: Duration = Duration::from_secs(600);
    const SOON: Duration = Duration::from_secs(5);

    fn listening(state: &str) -> (Listening<ToolSignInReturned>, SocketAddr) {
        let bound = Bound::new().unwrap();
        let address = bound.address();
        (
            listen(bound, State::new(state), Flow::Tools { issuer: Some("https://auth.example.com".into()) }, NEVER)
                .unwrap(),
            address,
        )
    }

    #[test]
    fn only_an_unambiguous_approval_gets_the_return_page() {
        for query in [
            "code=",
            "code=a&code=b",
            "code=a&error=x&error=y",
            "code=a&iss=wrong",
            "code=a&iss=x&iss=y",
            "code=a&client_id=x&client_id=y",
        ] {
            let (_listening, at) = listening("one");
            let back = fetch(&format!("http://{at}/callback?{query}&state=one"));
            assert_eq!(back.body, said(NOT_APPROVED), "{query}");
        }
    }

    #[test]
    fn it_takes_the_whole_query_sent_back_with_its_state_and_drops_any_other_redirect() {
        let (one, at) = listening("one");
        let (other, other_at) = listening("other");

        for target in
            ["/callback?code=c&state=other", "/callback?code=c", "/callback?state=one&state=other", "/callback"]
        {
            let dropped = fetch(&format!("http://{at}{target}"));
            assert_eq!((dropped.status, dropped.body), (400, said(NOT_OURS)), "{target}");
        }
        for target in ["/?code=c&state=one", "/callback/?code=c&state=one", "/Callback?code=c&state=one"] {
            assert_eq!(fetch(&format!("http://{at}{target}")).status, 404, "{target}");
        }
        assert!(one.ended().try_recv().is_err(), "none of those ended it");
        let back = fetch(&format!("http://{at}/callback?code=a%2Bb&state=one&iss=https%3A%2F%2Fauth.example.com"));

        assert_eq!((back.status, back.body), (200, APPROVED.to_owned()));
        let heard = ToolSignInReturned::new("code=a%2Bb&state=one&iss=https%3A%2F%2Fauth.example.com");
        assert_eq!(one.ended().recv_timeout(SOON).unwrap(), Ended::Heard(heard), "as it came");
        let refused = fetch(&format!("http://{other_at}/callback?error=access_denied&state=other"));
        assert_eq!((refused.status, refused.body), (200, said(NOT_APPROVED)));
        assert!(matches!(other.ended().recv_timeout(SOON).unwrap(), Ended::Heard(_)), "each hears its callback");
    }
}
