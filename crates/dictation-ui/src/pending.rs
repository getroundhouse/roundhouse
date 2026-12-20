//! Waiting for dictation to finish before submitting, for a host whose submitting key can do more than one thing, such
//! as the composer's Enter, which sends or queues. A host with one such action does it on
//! [`Event::Ended`](crate::Event::Ended) asking to submit.

use gpui_kit::{App, Entity};

use crate::Field;

/// Held only while a recording is underway, and however that ends, [`Pending::ended`] lets go of it, so ending or
/// hiding the field needs nothing more of the host.
pub struct Pending<T>(Option<T>);

impl<T> Default for Pending<T> {
    fn default() -> Self {
        Self(None)
    }
}

impl<T> Pending<T> {
    /// Whether to wait for `field` before submitting, as [`Field::finish_before_submit`] says, with `can_submit`
    /// whether the host could act now. When it waits, `then` is kept until the recording ends.
    pub fn wait(&mut self, field: &Entity<Field>, can_submit: bool, then: T, cx: &mut App) -> bool {
        let wait = field.update(cx, |field, cx| field.finish_before_submit(can_submit, cx));
        if wait {
            self.0 = Some(then);
        }
        wait
    }

    /// Lets go of it either way.
    pub fn ended(&mut self, submit: bool) -> Option<T> {
        self.0.take().filter(|_| submit)
    }
}
