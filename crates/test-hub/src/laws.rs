//! Every turn a test scripts has to be one an agent could give: as a hub goes, the log of each session a scripted agent
//! ran in is checked against the laws of a session's log.

use std::collections::BTreeSet;

use protocol::capability::laws;
use protocol::model::Seq;
use test_worker::scripted_capabilities;

use crate::harness::TestHub;

/// How much of an event a broken law shows of it.
const SHOWN: usize = 300;

impl TestHub {
    /// Each law broken in a session a scripted agent ran in, from the first event one of its runs recorded there, so
    /// the history a test seeded before isn't taken for its script.
    pub(crate) fn broken_laws(&self) -> Vec<String> {
        let Some(scripted) = self.scripted.lock().clone() else { return Vec::new() };
        let claimed = scripted.claimed();
        let sessions: BTreeSet<_> = scripted.started_specs().into_iter().map(|spec| spec.session_id).collect();
        let seeded = scripted_capabilities();
        let mut broken = Vec::new();
        for session in sessions {
            let log = self.events_from(&session, Seq::default());
            let scripted_from = log.iter().find(|event| event.run.is_some_and(|run| claimed.contains_key(&run)));
            let Some(scripted_from) = scripted_from.map(|event| event.seq) else { continue };
            let breaches = laws::check(&log, |run| claimed.get(&run).unwrap_or(&seeded));
            for breach in breaches.into_iter().filter(|breach| breach.seq >= scripted_from) {
                let event = log.iter().find(|event| event.seq == breach.seq).map(|event| format!("{:?}", event.body));
                let shown: String = event.unwrap_or_default().chars().take(SHOWN).collect();
                broken.push(format!("{:?} in session {session} at seq {}: {shown}", breach.law, breach.seq));
            }
        }
        broken
    }
}
