//! A successful preference request doesn't guarantee that iOS switched to that input.

use std::time::Instant;

use crate::microphone::{MicrophoneChoice, MicrophoneError};

enum Wake {
    Ended,
    Changed,
    ObserverGone,
}

pub(super) fn wait(
    mic: &MicrophoneChoice,
    mut current: impl FnMut() -> Option<MicrophoneChoice>,
    changes: &flume::Receiver<()>,
    closed: &flume::Receiver<()>,
    until: Instant,
) -> Result<(), MicrophoneError> {
    let mut selected = || current().is_some_and(|port| port.id == mic.id);
    while Instant::now() < until {
        if selected() {
            return Ok(());
        }
        let wake = flume::Selector::new()
            .recv(closed, |_| Wake::Ended)
            .recv(changes, |event| if event.is_ok() { Wake::Changed } else { Wake::ObserverGone })
            .wait_deadline(until);
        match wake {
            Ok(Wake::Ended) => return Err(MicrophoneError::Interrupted),
            Ok(Wake::Changed) => {}
            Ok(Wake::ObserverGone) | Err(_) => break,
        }
    }
    // A final read covers a switch whose notification hasn't arrived yet.
    if selected() { Ok(()) } else { Err(MicrophoneError::Disconnected(mic.name.clone())) }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::{Instant, MicrophoneChoice, MicrophoneError, wait};

    #[test]
    fn a_route_change_can_arrive_after_the_request_returns() {
        let saved = MicrophoneChoice { id: "headset".into(), name: "Headset".into() };
        let renamed = MicrophoneChoice { id: saved.id.clone(), name: "Studio".into() };
        let mut inputs = [None, Some(renamed)].into_iter();
        let (_stop, closed) = flume::bounded(1);
        let (notify, changes) = flume::bounded(1);
        notify.send(()).unwrap();
        wait(&saved, || inputs.next().unwrap(), &changes, &closed, Instant::now() + Duration::from_secs(1)).unwrap();
        assert!(changes.is_empty());
    }

    #[test]
    fn ending_dictation_interrupts_a_pending_route_without_waiting_for_a_change() {
        let mic = MicrophoneChoice { id: "headset".into(), name: "Headset".into() };
        let (stop, closed) = flume::bounded(1);
        let (_notify, changes) = flume::bounded(1);
        let current = || {
            stop.try_send(()).unwrap();
            None
        };
        let result = wait(&mic, current, &changes, &closed, Instant::now() + Duration::from_secs(1));
        assert_eq!(result, Err(MicrophoneError::Interrupted));
    }

    #[test]
    fn never_accept_a_different_port_with_the_same_name_even_if_the_system_accepted_the_request() {
        let saved = MicrophoneChoice { id: "original".into(), name: "Headset".into() };
        let other = MicrophoneChoice { id: "another".into(), name: saved.name.clone() };
        let (_stop, closed) = flume::bounded(1);
        let (_notify, changes) = flume::bounded(1);
        for current in [Some(other), None] {
            let result = wait(&saved, || current.clone(), &changes, &closed, Instant::now());
            assert_eq!(result, Err(MicrophoneError::Disconnected(saved.name.clone())));
        }
    }
}
