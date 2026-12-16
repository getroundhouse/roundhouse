//! Each kind of change, such as muting the sound output, is made and undone on its kind's thread, since each waits
//! on another process, such as `coreaudiod` while it restarts, which the app's thread mustn't. One thread for each
//! kind keeps a change from overtaking the undoing of the one before it.

use parking_lot::Mutex;

pub(crate) struct Changes<D> {
    thread: &'static str,
    /// `None` where there's nothing to undo.
    make: fn() -> Option<D>,
    undo: fn(D),
    before_undo: fn(&mut D, &flume::Receiver<Job>) -> Option<Job>,
    jobs: Mutex<Option<flume::Sender<Job>>>,
}

/// Undoes the change once dropped, if it was made.
pub(crate) struct Held {
    _release: flume::Sender<()>,
}

pub(crate) enum Job {
    /// Keep the change until `released` disconnects.
    Hold { released: flume::Receiver<()> },
    /// Answer once every job before it is done.
    Restored(flume::Sender<()>),
}

impl<D: 'static> Changes<D> {
    pub(crate) const fn new(thread: &'static str, make: fn() -> Option<D>, undo: fn(D)) -> Self {
        Self { thread, make, undo, before_undo: |_, _| None, jobs: Mutex::new(None) }
    }

    /// If another hold arrives while waiting, extend the change through it. Quitting ends the wait.
    pub(crate) const fn before_undo(mut self, wait: fn(&mut D, &flume::Receiver<Job>) -> Option<Job>) -> Self {
        self.before_undo = wait;
        self
    }

    /// Doesn't wait for the change. `None` where the thread couldn't start.
    pub(crate) fn hold(&self) -> Option<Held> {
        let (release, released) = flume::bounded(0);
        let mut jobs = self.jobs.lock();
        if jobs.is_none() {
            let (sender, taken) = flume::unbounded();
            let (make, undo, wait) = (self.make, self.undo, self.before_undo);
            let thread = std::thread::Builder::new().name(self.thread.to_string());
            thread.spawn(move || work(&taken, make, undo, wait)).ok()?;
            *jobs = Some(sender);
        }
        let sent = jobs.as_ref().is_some_and(|jobs| jobs.send(Job::Hold { released }).is_ok());
        sent.then_some(Held { _release: release })
    }

    /// Answers once every change let go of is undone, for the app to wait for as it quits, since the thread ends with
    /// the app. Disconnects instead where the thread has gone.
    pub(crate) fn restored(&self) -> flume::Receiver<()> {
        let (answer, answered) = flume::bounded(1);
        let jobs = self.jobs.lock().clone();
        match jobs {
            Some(jobs) => {
                let _ = jobs.send(Job::Restored(answer));
            }
            None => {
                let _ = answer.send(());
            }
        }
        answered
    }
}

fn work<D>(
    jobs: &flume::Receiver<Job>,
    make: impl Fn() -> Option<D>,
    undo: impl Fn(D),
    wait: impl Fn(&mut D, &flume::Receiver<Job>) -> Option<Job>,
) {
    for job in jobs {
        match job {
            Job::Hold { released } => {
                let changed = make();
                // Nothing is sent, so this returns once the `Held` is dropped.
                let _ = released.recv();
                let Some(mut changed) = changed else { continue };
                let restored = loop {
                    match wait(&mut changed, jobs) {
                        Some(Job::Hold { released }) => {
                            let _ = released.recv();
                        }
                        Some(Job::Restored(answer)) => break Some(answer),
                        None => break None,
                    }
                };
                undo(changed);
                if let Some(answer) = restored {
                    let _ = answer.send(());
                }
            }
            Job::Restored(answer) => {
                let _ = answer.send(());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use parking_lot::Mutex;

    use super::{Changes, Job, work};

    /// Long enough for anything a test waits on, which takes microseconds.
    const TIMEOUT: Duration = Duration::from_secs(10);

    /// A thread doing jobs whose change gives `changed`, what it's done in order, and word of each change as it's made.
    fn thread(changed: Option<u32>) -> (flume::Sender<Job>, Arc<Mutex<Vec<String>>>, flume::Receiver<()>) {
        let (jobs, taken) = flume::unbounded();
        let done = Arc::new(Mutex::new(Vec::new()));
        let (tells, making) = flume::unbounded();
        let (by_make, by_undo) = (done.clone(), done.clone());
        let make = move || {
            by_make.lock().push("make".to_string());
            let _ = tells.send(());
            changed
        };
        let undo = move |change: u32| by_undo.lock().push(format!("undo {change}"));
        std::thread::spawn(move || work(&taken, make, undo, |_, _| None));
        (jobs, done, making)
    }

    #[test]
    fn a_new_hold_keeps_the_pause_and_quitting_restores_it_without_waiting_for_the_device() {
        let (jobs, taken) = flume::unbounded();
        let (events, seen) = flume::unbounded();
        let worker = std::thread::spawn(move || {
            work(
                &taken,
                || events.send("pause").ok(),
                |()| events.send("play").unwrap(),
                |(), jobs| {
                    events.send("waiting").unwrap();
                    jobs.recv().ok()
                },
            );
        });
        for _ in 0..2 {
            let (hold, released) = flume::bounded(0);
            jobs.send(Job::Hold { released }).unwrap();
            drop(hold);
        }
        let (answer, restored) = flume::bounded(1);
        jobs.send(Job::Restored(answer)).unwrap();

        restored.recv_timeout(TIMEOUT).unwrap();

        assert_eq!(seen.try_iter().collect::<Vec<_>>(), ["pause", "waiting", "waiting", "play"]);
        drop(jobs);
        worker.join().unwrap();
    }

    #[test]
    fn what_is_changed_is_undone_once_let_go_of_and_before_anything_asked_after() {
        let (jobs, done, making) = thread(Some(7));
        let (release, released) = flume::bounded(0);
        jobs.send(Job::Hold { released }).unwrap();
        let (answer, restored) = flume::bounded(1);
        jobs.send(Job::Restored(answer)).unwrap();
        making.recv_timeout(TIMEOUT).unwrap();
        assert!(restored.is_empty(), "nothing is restored while the change is held");

        drop(release);

        restored.recv_timeout(TIMEOUT).unwrap();
        assert_eq!(*done.lock(), ["make", "undo 7"]);
    }

    #[test]
    fn what_was_not_changed_is_not_undone() {
        let (jobs, done, _) = thread(None);
        let (release, released) = flume::bounded(0);
        jobs.send(Job::Hold { released }).unwrap();
        drop(release);
        let (answer, restored) = flume::bounded(1);

        jobs.send(Job::Restored(answer)).unwrap();

        restored.recv_timeout(TIMEOUT).unwrap();
        assert_eq!(*done.lock(), ["make"]);
    }

    static UNDONE: Mutex<Vec<u32>> = Mutex::new(Vec::new());

    static CHANGES: Changes<u32> = Changes::new("test-changes", || Some(3), |change| UNDONE.lock().push(change));

    #[test]
    fn a_held_change_is_undone_on_its_thread_once_dropped() {
        let held = CHANGES.hold().unwrap();

        drop(held);

        CHANGES.restored().recv_timeout(TIMEOUT).unwrap();
        assert_eq!(*UNDONE.lock(), [3]);
    }
}
