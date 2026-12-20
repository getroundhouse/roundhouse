//! Bound first, so the hub's manifest can say where GitHub is to send the person back.

use std::io;
use std::time::Duration;

use protocol::client::github_apps::GithubManifestCode;
use ring::rand::{SecureRandom as _, SystemRandom};

use super::page;
use super::under::Under;
use crate::loopback::page::{Status, said};
use crate::loopback::{self, Answer, Asked};

protocol::tokens!(
    /// No one else knows it, so the listener takes a code only from the flow it started.
    ManifestState,
);

const MAKING: &str = "/make";
const MADE: &str = "/made";

pub(crate) struct Bound {
    bound: loopback::Bound,
    state: ManifestState,
}

/// Letting go of it stops it.
pub(crate) struct Listening {
    page_url: String,
    listening: loopback::Listening<GithubManifestCode>,
}

pub(crate) type Ended = loopback::Ended<GithubManifestCode>;

impl Bound {
    pub(crate) fn new() -> io::Result<Bound> {
        Ok(Bound { bound: loopback::Bound::new()?, state: new_state()? })
    }

    pub(crate) fn redirect_url(&self) -> String {
        format!("http://{}{MADE}", self.bound.address())
    }

    /// Answers the browser until it has the code, it's let go of, or `limit` has passed.
    pub(crate) fn serve(self, manifest: &serde_json::Value, under: &Under, limit: Duration) -> io::Result<Listening> {
        let Bound { bound, state } = self;
        let page_url = format!("http://{}{MAKING}?state={}", bound.address(), state.as_str());
        let making = page::making(manifest, &under.form(), &state);
        let listening = bound.serve(move |asked| answer(asked, &state, &making), limit)?;
        Ok(Listening { page_url, listening })
    }
}

impl Listening {
    pub(crate) fn page_url(&self) -> &str {
        &self.page_url
    }

    /// Nothing comes once it's been let go of.
    pub(crate) fn ended(&self) -> flume::Receiver<Ended> {
        self.listening.ended()
    }
}

fn answer(asked: &Asked, state: &ManifestState, making: &str) -> Answer<GithubManifestCode> {
    let ours = || asked.query.value("state").as_deref() == Some(state.as_str());
    let not_ours = || Answer::Page(Status::BadRequest, said(page::NOT_OURS));
    match asked.path.as_str() {
        MAKING if ours() => Answer::Page(Status::Ok, making.to_string()),
        MADE if ours() => match asked.query.value("code") {
            Some(code) => Answer::Heard {
                heard: GithubManifestCode::new(code),
                taken: said(page::BACK),
                late: said(page::STOPPED),
            },
            None => not_ours(),
        },
        MAKING | MADE => not_ours(),
        _ => Answer::nothing_here(),
    }
}

const DIGITS: &[u8; 16] = b"0123456789abcdef";

/// 128 bits from the system's source of randomness, as hex.
fn new_state() -> io::Result<ManifestState> {
    let mut bytes = [0_u8; 16];
    SystemRandom::new().fill(&mut bytes).map_err(|_| io::Error::other("the system gave no randomness"))?;
    let hex = bytes.iter().flat_map(|byte| [DIGITS[usize::from(byte >> 4)], DIGITS[usize::from(byte & 0xf)]]);
    Ok(ManifestState::new(hex.map(char::from).collect::<String>()))
}
