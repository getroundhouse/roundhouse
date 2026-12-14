// Changed for Roundhouse: a window can listen for shortcuts without delaying
// ordinary taps or sending a click to whatever the first finger landed on.

use smallvec::SmallVec;

use super::{
    App, GestureTuning, Instant, Pixels, Point, SingleSubscriberSet, Subscription, Window,
};
use crate::{TouchEvent, TouchId, TouchPhase};

type Listener = Box<dyn FnMut(usize, usize, &mut Window, &mut App)>;

pub(super) struct MultiFingerTaps {
    listeners: SingleSubscriberSet<Listener>,
    down: SmallVec<[(TouchId, Point<Pixels>); 4]>,
    current: Option<Tap>,
    previous: Option<Tap>,
    captured: bool,
}

struct Tap {
    time: Instant,
    center: Point<Pixels>,
    fingers: usize,
    count: usize,
}

impl Window {
    /// Runs a window shortcut after the last finger lifts on the specified tap.
    /// For example, (4, 2) means a four-finger double tap. While subscribed,
    /// overlapping fingers consume an unclaimed tap, even if the shortcut
    /// doesn't match. A scroll, long press or drag already underway keeps it.
    pub fn on_multi_finger_tap(
        &mut self,
        fingers: usize,
        taps: usize,
        mut callback: impl FnMut(&mut Window, &mut App) + 'static,
    ) -> Subscription {
        assert!(fingers >= 2, "a multi-finger tap needs at least two fingers");
        assert!(taps >= 1, "a shortcut needs at least one tap");
        let tracker = self.multi_finger_taps.get_or_insert_with(|| {
            Box::new(MultiFingerTaps {
                listeners: SingleSubscriberSet::new(),
                down: SmallVec::new(),
                current: None,
                previous: None,
                captured: false,
            })
        });
        if tracker.listeners.is_empty() {
            tracker.previous = None;
        }
        tracker.listeners.insert(Box::new(move |size, count, window, cx| {
            if size == fingers && count == taps {
                callback(window, cx);
            }
        }))
    }

    pub(super) fn dispatch_multi_finger_tap(&mut self, event: &TouchEvent, cx: &mut App) -> bool {
        let Some(tracker) = self.multi_finger_taps.as_mut() else {
            return false;
        };
        if tracker.listeners.is_empty() && !tracker.captured {
            self.multi_finger_taps = None;
            return false;
        }
        let now = cx.background_executor().now();
        if event.phase == TouchPhase::Started {
            if tracker.down.iter().any(|(id, _)| *id == event.id) {
                return tracker.captured;
            }
            if tracker.down.len() == 1 && !tracker.captured {
                tracker.captured = self.touch_gestures.take_pending_tap(tracker.down[0].0);
                if tracker.captured {
                    self.long_press_timer.take();
                } else {
                    tracker.current = None;
                }
            }
            tracker.start(event, now);
            return tracker.captured;
        }

        let captured = tracker.captured;
        if let Some((fingers, count)) = tracker.update(event, now, self.touch_gestures.tuning()) {
            tracker.listeners.clone().retain(|listener| {
                listener(fingers, count, self, cx);
                true
            });
        }
        captured
    }
}

impl MultiFingerTaps {
    fn start(&mut self, event: &TouchEvent, now: Instant) {
        if self.down.is_empty() {
            self.current = Some(Tap { time: now, center: event.position, fingers: 1, count: 1 });
        } else if let Some(tap) = &mut self.current {
            if self.down.len() != tap.fingers {
                // A new finger replaced one that had already lifted.
                self.current = None;
            } else {
                tap.fingers += 1;
                tap.center += (event.position - tap.center) * (1.0 / tap.fingers as f32);
            }
        }
        self.down.push((event.id, event.position));
    }

    fn update(
        &mut self,
        event: &TouchEvent,
        now: Instant,
        tuning: GestureTuning,
    ) -> Option<(usize, usize)> {
        let index = self.down.iter().position(|(id, _)| *id == event.id)?;
        if event.phase == TouchPhase::Cancelled
            || (event.position - self.down[index].1).magnitude() > f64::from(tuning.touch_slop)
        {
            self.current = None;
        }
        if event.phase == TouchPhase::Moved {
            return None;
        }
        self.down.swap_remove(index);
        if !self.down.is_empty() {
            return None;
        }

        self.captured = false;
        let previous = self.previous.take();
        let mut tap = self.current.take()?;
        if tap.fingers < 2 || now - tap.time >= tuning.long_press_duration {
            return None;
        }
        // Touch IDs and arrival order change between taps. Compare the centers.
        if let Some(last) = previous
            && last.fingers == tap.fingers
            && tap.time - last.time <= tuning.multi_tap_interval
            && (tap.center - last.center).magnitude() <= f64::from(tuning.multi_tap_slop)
        {
            tap.count = last.count + 1;
        }
        tap.time = now;
        let result = (tap.fingers, tap.count);
        self.previous = Some(tap);
        Some(result)
    }
}
