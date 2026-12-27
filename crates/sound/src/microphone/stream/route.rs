//! A successful preference request doesn't guarantee that iOS switched to that input.

use std::time::Instant;

use crate::microphone::{MicrophoneChoice, MicrophoneError};

enum Wake {
    Ended,
    Changed,
    ObserverGone,
}

/// Returns once the system has moved to `mic`, or at `until` if it hasn't, when the recording goes on with the input
/// the system chose. It fails only for a recording that ended meanwhile.
pub(super) fn wait(
    mic: &MicrophoneChoice,
    mut current: impl FnMut() -> Option<MicrophoneChoice>,
    changes: &flume::Receiver<()>,
    closed: &flume::Receiver<()>,
    until: Instant,
) -> Result<(), MicrophoneError> {
    while Instant::now() < until && current().is_none_or(|port| port.id != mic.id) {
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
    Ok(())
}

/// Start a unit to bring over a headset, but only give it the recording callback if the handoff works.
/// The audio thread checks for the callback without waiting and keeps it for the rest of the recording.
pub(super) fn pending<F: FnMut(&[f32])>() -> (flume::Sender<F>, impl FnMut(&[f32])) {
    let (send, receive) = flume::bounded(1);
    let mut live: Option<F> = None;
    (send, move |samples| {
        if live.is_none() {
            live = receive.try_recv().ok();
        }
        if let Some(hear) = live.as_mut() {
            hear(samples);
        }
    })
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::{Instant, MicrophoneChoice, MicrophoneError, wait};

    #[test]
    fn samples_from_the_temporary_input_never_reach_the_recording() {
        let mut heard = Vec::new();
        {
            let (send, mut render) = super::pending();
            render(&[1.0]);
            send.send(|samples: &[f32]| heard.extend_from_slice(samples)).unwrap();
            render(&[2.0]);
            render(&[3.0]);
        }
        assert_eq!(heard, [2.0, 3.0]);
    }

    #[test]
    fn a_route_change_can_arrive_after_the_request_returns() {
        let saved = MicrophoneChoice { id: "headset".into(), name: "Headset".into() };
        let renamed = MicrophoneChoice { id: saved.id.clone(), name: "Studio".into() };
        let mut inputs = [None, Some(renamed)].into_iter();
        let (_stop, closed) = flume::bounded(1);
        let (notify, changes) = flume::bounded(1);
        notify.send(()).unwrap();
        wait(&saved, || inputs.next().unwrap(), &changes, &closed, Instant::now() + waiting::LIMIT).unwrap();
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
        let result = wait(&mic, current, &changes, &closed, Instant::now() + waiting::LIMIT);
        assert_eq!(result, Err(MicrophoneError::Interrupted));
    }

    #[test]
    fn a_system_that_never_moves_to_the_microphone_is_waited_for_until_the_time_given_and_no_longer() {
        let saved = MicrophoneChoice { id: "original".into(), name: "Headset".into() };
        let other = MicrophoneChoice { id: "another".into(), name: saved.name.clone() };
        let (_stop, closed) = flume::bounded(1);
        for current in [Some(other), None] {
            let (notify, changes) = flume::bounded(1);
            notify.send(()).unwrap();
            drop(notify);
            let mut looks = 0;
            let result = wait(
                &saved,
                || {
                    looks += 1;
                    current.clone()
                },
                &changes,
                &closed,
                Instant::now() + waiting::LIMIT,
            );
            assert_eq!(result, Ok(()));
            assert!(changes.is_empty(), "a change to another input is read, and the wait goes on");
            assert_eq!(looks, 2, "it checked again after the route change before the observer closed");
        }
        // `flume::Selector::wait_deadline` uses `std::time::Instant` directly with no injectable clock.
        let (_notify, changes) = flume::bounded(1);
        let until = Instant::now() + Duration::from_millis(20);
        assert_eq!(wait(&saved, || None, &changes, &closed, until), Ok(()));
        assert!(Instant::now() >= until);
    }
}
