use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use browser::{Browser, Builds, Contexts, StartError, UpdateError, Updated};
use parking_lot::Mutex;
use protocol::client::error_chain;
use tokio::sync::{Notify, oneshot};
use tokio::time::MissedTickBehavior;
use tracing::warn;

use super::builds::HubChrome;
use super::keeper::keep;
use super::sessions::{BrowserError, BrowserSessions, Running, State};

impl BrowserSessions {
    /// The browser that runs, which is started if none is, once the one before has stopped, since they'd share the
    /// profile. A hub with no build downloads one first.
    pub(super) async fn running_browser(&self) -> Result<Contexts, BrowserError> {
        let before = {
            let mut state = self.state.lock();
            if let Some(running) = &state.running {
                return Ok(running.contexts.clone());
            }
            refused(&state)?;
            state.keeper.take()
        };
        if let Some(before) = before {
            let _ = before.await;
            refused(&self.state.lock())?;
        }
        let (dir, builds) = self.builds()?;
        let ensuring = builds.clone();
        let ensured = tokio::task::spawn_blocking(move || ensuring.ensure()).await;
        ensured.map_err(|e| UpdateError::Folder { path: dir.to_path_buf(), source: io::Error::other(e) })??;
        let (browser, events) = Browser::start(&builds, &dir.join("profile"), &dir.join("chrome.log")).await?;
        let contexts = match Contexts::follow(browser.client(), events).await {
            Ok(contexts) => contexts,
            Err(e) => {
                browser.stop().await;
                return Err(e.into());
            }
        };
        let (keeping, asked_to_stop) = oneshot::channel();
        let nudge = Arc::new(Notify::new());
        let kept = {
            let mut state = self.state.lock();
            if let Err(refused) = refused(&state) {
                Err((browser, refused))
            } else {
                let kept = Arc::clone(&self.state);
                let keeper = keep(browser, kept, contexts.clone(), asked_to_stop, Arc::clone(&nudge));
                state.keeper = Some(tokio::spawn(keeper));
                state.running = Some(Running { contexts: contexts.clone(), _keep: keeping, nudge });
                Ok(())
            }
        };
        if let Err((browser, refused)) = kept {
            browser.stop().await;
            return Err(refused);
        }
        Ok(contexts)
    }

    /// The hub's browser folder, which only its user can open, and which this makes, and the builds of Chrome in it.
    fn builds(&self) -> Result<(&Path, Builds), BrowserError> {
        let HubChrome { dir, source } = self.chrome.as_ref().ok_or(BrowserError::NoBuild)?;
        private_files::create_dir_all(dir).map_err(|source| StartError::Folder { path: dir.clone(), source })?;
        Ok((dir, Builds::new(dir.join("builds"), source.clone())))
    }

    /// Looking for a newer Stable build at once, and then every [`BrowserSessions::look_every`]. `None` for a hub that
    /// runs no browser.
    pub(super) fn looks(&self) -> Option<impl Future<Output = ()> + Send + 'static> {
        let HubChrome { dir, source } = self.chrome.clone()?;
        let builds = Builds::new(dir.join("builds"), source);
        Some(look_for_builds(dir, builds, self.look_every, Arc::clone(&self.state)))
    }
}

/// Why no browser may start now: the hub is stopping, or the browser has been turned off.
fn refused(state: &State) -> Result<(), BrowserError> {
    if state.stopped {
        Err(BrowserError::Stopping)
    } else if state.on {
        Ok(())
    } else {
        Err(BrowserError::Off)
    }
}

/// A look that fails, as when Google's listing can't be reached, is logged, and the browser carries on with the build
/// it has. One that finds no build here and can't download one leaves the first session to try again. *Unconfirmed:*
/// once a day, and carrying on. A newer build downloaded leaves only it and the one before, to go back to, so a hub
/// that never starts its browser doesn't keep every build it downloaded.
async fn look_for_builds(dir: PathBuf, builds: Builds, every: Duration, state: Arc<Mutex<State>>) {
    let mut looks = tokio::time::interval(every);
    // Tokio's timers don't count the time a machine sleeps, so a hub that slept looks a day after it woke.
    looks.set_missed_tick_behavior(MissedTickBehavior::Delay);
    loop {
        looks.tick().await;
        State::note_look_tick(&mut state.lock());
        let (in_dir, looking) = (dir.clone(), builds.clone());
        let looked = tokio::task::spawn_blocking(move || {
            private_files::create_dir_all(&in_dir).map_err(|source| UpdateError::Folder { path: in_dir, source })?;
            looking.update()
        })
        .await;
        match looked {
            Ok(Ok(Updated::Downloaded(_))) => older_removed(&builds, &state).await,
            Ok(Ok(Updated::AlreadyHere(_) | Updated::PassedOver(_))) => {}
            Ok(Err(e)) => {
                warn!(name: "browser.not_updated", error = error_chain(&e), "Couldn't look for a newer build of Chrome");
            }
            Err(e) => warn!(name: "browser.not_updated", error = %e, "Looking for a newer build of Chrome stopped"),
        }
        State::note_look_completed(&mut state.lock());
    }
}

/// Removes the builds no longer kept, unless a browser runs, which may run one of them, and whose next start removes
/// them instead.
async fn older_removed(builds: &Builds, state: &Mutex<State>) {
    if state.lock().running.is_some() {
        return;
    }
    let tidying = builds.clone();
    match tokio::task::spawn_blocking(move || tidying.tidy()).await {
        Ok(Ok(())) => {}
        Ok(Err(error)) => {
            warn!(name: "browser.untidied", %error, "Couldn't remove the builds of Chrome no longer kept");
        }
        Err(error) => warn!(name: "browser.untidied", %error, "Removing the builds of Chrome no longer kept stopped"),
    }
}
