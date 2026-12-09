use std::time::Duration;

use notify::event::{AccessKind, AccessMode};
use notify::{Event, EventKind};
use tokio::sync::{Notify, watch};

#[derive(Debug)]
pub(crate) enum Told<'a> {
    LostTrack,
    /// Every git command opens `HEAD` and the config, and a watch reads what it watches, so counting these would wake
    /// every watch for ever.
    NothingWritten,
    Changed(&'a Event),
}

impl<'a> Told<'a> {
    pub(crate) fn of(event: &'a notify::Result<Event>) -> Self {
        let Ok(event) = event else { return Self::LostTrack };
        if event.need_rescan() {
            return Self::LostTrack;
        }
        if let EventKind::Access(access) = event.kind
            && access != AccessKind::Close(AccessMode::Write)
        {
            return Self::NothingWritten;
        }
        Self::Changed(event)
    }
}

/// How long writes are quiet before what they wrote is taken to have settled, since a save or a checkout writes several
/// files in a row.
pub(crate) const QUIET: Duration = Duration::from_millis(100);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Settling {
    /// How long nothing must be heard before what was heard is read, since a checkout or a save writes several files
    /// one after another.
    pub(crate) quiet: Duration,
    /// `None` waits for `quiet` however long the writes go on.
    pub(crate) at_most: Option<Duration>,
    /// How often a watch reads with nothing heard, since the OS can drop events, and some filesystems, such as a
    /// network's or one shared into a VM, don't report every change.
    pub(crate) at_least_every: Duration,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Woke {
    Heard,
    Due,
    Stopping,
}

impl Settling {
    /// `wake` holds one telling while nothing waits, so what was heard while the watch was reading wakes this at once.
    #[expect(
        clippy::disallowed_methods,
        reason = "a watch reads at least every `at_least_every`, and once what it heard has been quiet for `quiet`"
    )]
    pub(crate) async fn wait(&self, wake: &Notify, stopping: &mut watch::Receiver<bool>) -> Woke {
        tokio::select! {
            () = wake.notified() => {}
            () = tokio::time::sleep(self.at_least_every) => return Woke::Due,
            _ = stopping.wait_for(|stopping| *stopping) => return Woke::Stopping,
        }
        let at_most = async {
            match self.at_most {
                Some(at_most) => tokio::time::sleep(at_most).await,
                None => std::future::pending().await,
            }
        };
        tokio::pin!(at_most);
        loop {
            tokio::select! {
                () = wake.notified() => {}
                () = tokio::time::sleep(self.quiet) => return Woke::Heard,
                () = &mut at_most => return Woke::Heard,
                _ = stopping.wait_for(|stopping| *stopping) => return Woke::Stopping,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use notify::event::{CreateKind, DataChange, Flag, ModifyKind};

    use super::*;

    #[test]
    fn only_what_writes_or_loses_track_is_told_as_a_change() {
        let event = |kind| Ok(Event::new(kind).add_path("/w/a.rs".into()));
        let cases = [
            (event(EventKind::Modify(ModifyKind::Data(DataChange::Any))), "changed"),
            (event(EventKind::Access(AccessKind::Close(AccessMode::Write))), "changed"),
            (event(EventKind::Create(CreateKind::File)), "changed"),
            (event(EventKind::Access(AccessKind::Open(AccessMode::Read))), "nothing written"),
            (event(EventKind::Access(AccessKind::Close(AccessMode::Read))), "nothing written"),
            (Ok(Event::new(EventKind::Other).set_flag(Flag::Rescan)), "lost track"),
            (Err(notify::Error::generic("the watcher failed")), "lost track"),
        ];

        for (event, said) in &cases {
            let told = match Told::of(event) {
                Told::LostTrack => "lost track",
                Told::NothingWritten => "nothing written",
                Told::Changed(_) => "changed",
            };
            assert_eq!(told, *said, "{event:?}");
        }
    }

    const SETTLING: Settling = Settling {
        quiet: Duration::from_millis(100),
        at_most: Some(Duration::from_secs(1)),
        at_least_every: Duration::from_mins(5),
    };

    async fn waited(settling: Settling, every: Duration, for_: Duration) -> (Woke, Duration) {
        let wake = Arc::new(Notify::new());
        let (_stop, mut stopping) = watch::channel(false);
        let telling = wake.clone();
        let tells = tokio::spawn(async move {
            let started = tokio::time::Instant::now();
            while started.elapsed() <= for_ {
                telling.notify_one();
                #[expect(clippy::disallowed_methods, reason = "writes heard at a pace, on a paused clock")]
                tokio::time::sleep(every).await;
            }
        });
        tokio::task::yield_now().await;
        let started = tokio::time::Instant::now();
        let returned = settling.wait(&wake, &mut stopping).await;
        tells.abort();
        (returned, started.elapsed())
    }

    /// A watch with no `at_most` waits for the writes to stop.
    #[tokio::test(start_paused = true)]
    async fn a_watch_reads_once_writes_stop_or_once_they_have_gone_on_too_long() {
        let quick = waited(SETTLING, Duration::from_millis(10), Duration::from_millis(50)).await;
        let endless = waited(SETTLING, Duration::from_millis(10), Duration::from_mins(1)).await;
        let patient = Settling { at_most: None, ..SETTLING };
        let long = waited(patient, Duration::from_millis(10), Duration::from_secs(3)).await;

        assert_eq!(quick.0, Woke::Heard);
        assert!((Duration::from_millis(100)..Duration::from_millis(200)).contains(&quick.1), "{:?}", quick.1);
        assert_eq!(endless, (Woke::Heard, Duration::from_secs(1)));
        assert_eq!(long.0, Woke::Heard);
        assert!(long.1 > Duration::from_secs(3), "{:?}", long.1);
    }

    #[tokio::test(start_paused = true)]
    async fn a_watch_that_hears_nothing_reads_every_few_minutes() {
        let wake = Notify::new();
        let (_stop, mut stopping) = watch::channel(false);
        let started = tokio::time::Instant::now();

        let returned = SETTLING.wait(&wake, &mut stopping).await;

        assert_eq!((returned, started.elapsed()), (Woke::Due, Duration::from_mins(5)));
    }
}
