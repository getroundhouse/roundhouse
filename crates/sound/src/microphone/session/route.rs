//! iOS can change the session's route after a request returns, and tell observers later still.

use std::time::Instant;

use crate::microphone::{MicrophoneChoice, MicrophoneError};

enum Wake {
    Ended,
    Changed,
    ObserverGone,
}

/// Waits for iOS to route to `mic`, since a successful preference request doesn't guarantee that it switched.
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
        if !changed(changes, closed, until)? {
            break;
        }
    }
    // A final read covers a switch whose notification hasn't arrived yet.
    if selected() { Ok(()) } else { Err(MicrophoneError::Disconnected(mic.name.clone())) }
}

/// Waits for the next change on `changes`, which may have come before the wait began. Gives `false` once `until`
/// passes or the observer has gone.
pub(super) fn changed(
    changes: &flume::Receiver<()>,
    closed: &flume::Receiver<()>,
    until: Instant,
) -> Result<bool, MicrophoneError> {
    let wake = flume::Selector::new()
        .recv(closed, |_| Wake::Ended)
        .recv(changes, |event| if event.is_ok() { Wake::Changed } else { Wake::ObserverGone })
        .wait_deadline(until);
    match wake {
        Ok(Wake::Ended) => Err(MicrophoneError::Interrupted),
        Ok(Wake::Changed) => Ok(true),
        Ok(Wake::ObserverGone) | Err(_) => Ok(false),
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::{Instant, MicrophoneChoice, MicrophoneError, changed, wait};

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
    fn a_route_change_ends_the_wait_even_if_it_came_before_the_wait_began() {
        let (_stop, closed) = flume::bounded(1);
        let (notify, changes) = flume::bounded(1);
        notify.send(()).unwrap();

        let result = changed(&changes, &closed, Instant::now() + Duration::from_secs(5));

        assert_eq!(result, Ok(true));
        assert!(changes.is_empty());
    }

    #[test]
    fn without_a_route_change_the_wait_lasts_until_its_bound_and_goes_on() {
        let (_stop, closed) = flume::bounded(1);
        let (_notify, changes) = flume::bounded(1);
        let until = Instant::now() + Duration::from_millis(50);

        let result = changed(&changes, &closed, until);

        assert_eq!(result, Ok(false));
        assert!(Instant::now() >= until);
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
