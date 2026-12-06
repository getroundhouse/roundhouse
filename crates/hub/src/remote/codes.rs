//! Only ever in memory, so a hub that restarts forgets them.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use protocol::pairing::{Device, PairingCode};

#[derive(Default)]
pub(crate) struct Codes {
    codes: HashMap<PairingCode, Code>,
}

struct Code {
    expires_at: Instant,
    state: State,
}

enum State {
    Live,
    /// A device is pairing with it. It can't be used again, whether or not that works.
    Claimed,
    /// Kept until it would have expired, so whoever is waiting on it hears which device it paired, however late
    /// they ask.
    Paired(Device),
}

#[derive(Debug, PartialEq)]
pub(crate) enum Waiting {
    Paired(Device),
    Until(Instant),
    /// It expired, or there never was one.
    Gone,
}

impl Codes {
    /// Makes a code that works until `life` has passed, and lets go of those that have expired, which every question of
    /// a code already answers as if they had.
    pub(crate) fn add(&mut self, code: PairingCode, now: Instant, life: Duration) -> Instant {
        self.codes.retain(|_, code| now < code.expires_at);
        let expires_at = now + life;
        self.codes.insert(code, Code { expires_at, state: State::Live });
        expires_at
    }

    pub(crate) fn is_live(&self, code: &PairingCode, now: Instant) -> bool {
        matches!(self.codes.get(code), Some(Code { expires_at, state: State::Live }) if now < *expires_at)
    }

    /// Claims `code`, which works only once, and only before it expires, and says whether it did.
    pub(crate) fn claim(&mut self, code: &PairingCode, now: Instant) -> bool {
        let live = self.is_live(code, now);
        if let Some(claimed) = self.codes.get_mut(code).filter(|_| live) {
            claimed.state = State::Claimed;
        }
        live
    }

    /// Gives back a code that was claimed, when pairing with it failed before the device was listed, so it can be used
    /// again until it expires.
    pub(crate) fn release(&mut self, code: &PairingCode) {
        if let Some(code @ Code { state: State::Claimed, .. }) = self.codes.get_mut(code) {
            code.state = State::Live;
        }
    }

    pub(crate) fn paired(&mut self, code: &PairingCode, device: Device) {
        if let Some(code) = self.codes.get_mut(code) {
            code.state = State::Paired(device);
        }
    }

    pub(crate) fn waiting(&self, code: &PairingCode, now: Instant) -> Waiting {
        match self.codes.get(code) {
            Some(Code { expires_at, state: State::Paired(device) }) if now < *expires_at => {
                Waiting::Paired(device.clone())
            }
            Some(Code { expires_at, state: State::Live | State::Claimed }) if now < *expires_at => {
                Waiting::Until(*expires_at)
            }
            Some(_) | None => Waiting::Gone,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIFE: Duration = Duration::from_secs(600);

    fn phone() -> Device {
        Device { id: "d".into(), name: "phone".into(), paired_at_ms: 1, last_seen_ms: 1, connections: 0 }
    }

    #[spec_link::spec("hubs.md", "you-pair-a-device-with-your-hub-by-opening-a-link-that-works-once")]
    #[test]
    fn a_code_pairs_once() {
        let (mut codes, now, code) = (Codes::default(), Instant::now(), PairingCode::from("c"));
        codes.add(code.clone(), now, LIFE);

        assert!(codes.claim(&code, now));

        assert!(!codes.claim(&code, now));
        codes.paired(&code, phone());
        assert!(!codes.claim(&code, now));
        assert!(!codes.claim(&PairingCode::from("never made"), now));
    }

    #[spec_link::spec("hubs.md", "you-pair-a-device-with-your-hub-by-opening-a-link-that-works-once")]
    #[test]
    fn a_code_whose_pairing_failed_works_again() {
        let (mut codes, now, code) = (Codes::default(), Instant::now(), PairingCode::from("c"));
        codes.add(code.clone(), now, LIFE);
        assert!(codes.claim(&code, now));

        codes.release(&code);

        assert!(codes.claim(&code, now));
        codes.paired(&code, phone());
        codes.release(&code);
        assert!(!codes.claim(&code, now), "a code that paired a device stays used");
    }

    #[spec_link::spec("hubs.md", "you-pair-a-device-with-your-hub-by-opening-a-link-that-works-once")]
    #[test]
    fn a_code_stops_working_when_it_expires() {
        let (mut codes, now, code) = (Codes::default(), Instant::now(), PairingCode::from("c"));
        let expires_at = codes.add(code.clone(), now, LIFE);

        assert!(!codes.claim(&code, expires_at));
        assert_eq!(codes.waiting(&code, expires_at), Waiting::Gone);
    }

    #[test]
    fn whoever_waits_on_a_code_hears_which_device_paired_until_it_would_have_expired() {
        let (mut codes, now, code) = (Codes::default(), Instant::now(), PairingCode::from("c"));
        let expires_at = codes.add(code.clone(), now, LIFE);
        assert_eq!(codes.waiting(&code, now), Waiting::Until(expires_at));
        assert!(codes.claim(&code, now));
        assert_eq!(codes.waiting(&code, now), Waiting::Until(expires_at));

        codes.paired(&code, phone());

        assert_eq!(codes.waiting(&code, now), Waiting::Paired(phone()));
        assert_eq!(codes.waiting(&code, expires_at), Waiting::Gone);
        assert_eq!(codes.codes.len(), 1);
        codes.add(PairingCode::from("next"), expires_at, LIFE);
        assert_eq!(codes.codes.len(), 1, "the expired code was let go of as the next was made");
    }
}
