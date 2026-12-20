//! Only ever in memory, so a hub that restarts forgets them.

use std::collections::HashMap;
use std::time::Duration;

use protocol::client::pairing::{PairedDevice, PairingId, Status};
use protocol::pairing::PairingCode;
use tokio::sync::watch;
use tokio::time::Instant;

#[derive(Default)]
pub(crate) struct Codes {
    codes: HashMap<PairingCode, Code>,
}

struct Code {
    id: PairingId,
    expires_at_ms: i64,
    expires_at: Instant,
    state: watch::Sender<State>,
}

enum State {
    Live,
    /// An interrupted claim stays taken. Only a known failure before listing can release it.
    Claimed,
    /// Kept until it would have expired, so whoever is waiting on it hears which device it paired, however late
    /// they ask.
    Paired(PairedDevice),
}

/// A receiver retains neither the code nor the link.
pub(crate) struct Waiting {
    expires_at_ms: i64,
    expires_at: Instant,
    state: watch::Receiver<State>,
}

impl Code {
    fn subscribe(&self) -> Waiting {
        Waiting { expires_at_ms: self.expires_at_ms, expires_at: self.expires_at, state: self.state.subscribe() }
    }
}

impl Waiting {
    pub(crate) fn current(&mut self, now: Instant) -> Status {
        if now >= self.expires_at {
            return Status::Expired;
        }
        match &*self.state.borrow_and_update() {
            State::Live | State::Claimed => Status::Waiting { expires_at_ms: self.expires_at_ms },
            State::Paired(device) => Status::Paired(device.clone()),
        }
    }

    pub(crate) async fn finish(mut self) -> Status {
        loop {
            let current = self.current(Instant::now());
            if !matches!(current, Status::Waiting { .. }) {
                return current;
            }
            if !matches!(tokio::time::timeout_at(self.expires_at, self.state.changed()).await, Ok(Ok(()))) {
                return Status::Expired;
            }
        }
    }
}

impl Codes {
    /// Readers already treat expired codes as absent, so the next invitation can free them.
    pub(crate) fn add(&mut self, code: PairingCode, id: PairingId, expires_at_ms: i64, now: Instant, life: Duration) {
        self.codes.retain(|_, code| now < code.expires_at);
        let expires_at = now + life;
        self.codes.insert(code, Code { id, expires_at_ms, expires_at, state: watch::Sender::new(State::Live) });
    }

    pub(crate) fn is_live(&self, code: &PairingCode, now: Instant) -> bool {
        self.codes.get(code).is_some_and(|c| now < c.expires_at && matches!(*c.state.borrow(), State::Live))
    }

    pub(crate) fn claim(&mut self, code: &PairingCode, now: Instant) -> bool {
        if !self.is_live(code, now) {
            return false;
        }
        self.codes[code].state.send_replace(State::Claimed);
        true
    }

    /// Only a failure before listing the key can release a claim.
    pub(crate) fn release(&mut self, code: &PairingCode) {
        if let Some(code) = self.codes.get(code).filter(|c| matches!(*c.state.borrow(), State::Claimed)) {
            code.state.send_replace(State::Live);
        }
    }

    pub(crate) fn paired(&mut self, code: &PairingCode, device: PairedDevice) {
        if let Some(code) = self.codes.get(code) {
            code.state.send_replace(State::Paired(device));
        }
    }

    #[cfg(test)]
    pub(crate) fn is_empty(&self) -> bool {
        self.codes.is_empty()
    }

    #[cfg(any(test, feature = "testing"))]
    pub(crate) fn watchers(&self) -> usize {
        self.codes.values().map(|code| code.state.receiver_count()).sum()
    }

    // Goes at client protocol 8. Clients on 6 wait with the code.
    pub(crate) fn waiting(&self, code: &PairingCode) -> Option<Waiting> {
        self.codes.get(code).map(Code::subscribe)
    }

    pub(crate) fn status(&self, id: &PairingId) -> Option<Waiting> {
        self.codes.values().find(|c| c.id == *id).map(Code::subscribe)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIFE: Duration = Duration::from_secs(600);

    fn phone() -> PairedDevice {
        PairedDevice { id: "d".into(), name: "phone".into(), paired_at_ms: 1 }
    }

    #[test]
    fn a_code_pairs_once() {
        let (mut codes, now, code) = (Codes::default(), Instant::now(), PairingCode::from("c"));
        codes.add(code.clone(), "id".into(), 123, now, LIFE);

        assert!(codes.claim(&code, now));

        assert!(!codes.claim(&code, now));
        codes.paired(&code, phone());
        assert!(!codes.claim(&code, now));
        assert!(!codes.claim(&PairingCode::from("never made"), now));
    }

    #[test]
    fn a_code_whose_pairing_failed_works_again() {
        let (mut codes, now, code) = (Codes::default(), Instant::now(), PairingCode::from("c"));
        codes.add(code.clone(), "id".into(), 123, now, LIFE);
        assert!(codes.claim(&code, now));

        codes.release(&code);

        assert!(codes.claim(&code, now));
        codes.paired(&code, phone());
        codes.release(&code);
        assert!(!codes.claim(&code, now), "a code that paired a device stays used");
    }

    #[test]
    fn a_code_stops_working_when_it_expires() {
        let (mut codes, now, code) = (Codes::default(), Instant::now(), PairingCode::from("c"));
        let expires_at = now + LIFE;
        codes.add(code.clone(), "id".into(), 123, now, LIFE);

        assert!(!codes.claim(&code, expires_at));
        assert_eq!(codes.waiting(&code).unwrap().current(expires_at), Status::Expired);
    }

    #[test]
    fn whoever_waits_on_a_code_hears_which_device_paired_until_it_would_have_expired() {
        let (mut codes, now, code) = (Codes::default(), Instant::now(), PairingCode::from("c"));
        let expires_at = now + LIFE;
        codes.add(code.clone(), "id".into(), 123, now, LIFE);
        assert_eq!(codes.waiting(&code).unwrap().current(now), Status::Waiting { expires_at_ms: 123 });
        assert!(codes.claim(&code, now));
        assert_eq!(codes.waiting(&code).unwrap().current(now), Status::Waiting { expires_at_ms: 123 });

        codes.paired(&code, phone());

        assert_eq!(codes.waiting(&code).unwrap().current(now), Status::Paired(phone()));
        assert_eq!(codes.waiting(&code).unwrap().current(expires_at), Status::Expired);
        assert_eq!(codes.codes.len(), 1);
        codes.add(PairingCode::from("next"), "new".into(), 456, expires_at, LIFE);
        assert_eq!(codes.codes.len(), 1, "the expired code was let go of as the next was made");
    }
}
