use std::io;
use std::sync::Arc;

use browser::{Browser, Builds, Contexts, Source, StartError, UpdateError};
use tokio::sync::{Notify, oneshot};

use super::keeper::keep;
use super::sessions::{BrowserError, BrowserSessions, Running};

impl BrowserSessions {
    /// The browser that runs, which is started if none is, once the one before has stopped, since they'd share the
    /// profile. A hub with no build downloads one first.
    pub(super) async fn running_browser(&self) -> Result<Contexts, BrowserError> {
        let before = {
            let mut state = self.state.lock();
            if let Some(running) = &state.running {
                return Ok(running.contexts.clone());
            }
            if state.stopped {
                return Err(BrowserError::Stopping);
            }
            state.keeper.take()
        };
        if let Some(before) = before {
            let _ = before.await;
        }
        let builds = self.builds().await?;
        let (browser, events) =
            Browser::start(&builds, &self.dir.join("profile"), &self.dir.join("chrome.log")).await?;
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
            if state.stopped {
                Err(browser)
            } else {
                state.started += 1;
                let (number, kept) = (state.started, Arc::clone(&self.state));
                let keeper = keep(browser, number, kept, contexts.clone(), asked_to_stop, Arc::clone(&nudge));
                state.keeper = Some(tokio::spawn(keeper));
                state.running = Some(Running { contexts: contexts.clone(), number, _keep: keeping, nudge });
                Ok(())
            }
        };
        if let Err(browser) = kept {
            browser.stop().await;
            return Err(BrowserError::Stopping);
        }
        Ok(contexts)
    }

    /// The builds of Chrome, with one downloaded if there's none.
    async fn builds(&self) -> Result<Builds, BrowserError> {
        let in_dir = |source| StartError::Folder { path: self.dir.clone(), source };
        private_files::create_dir_all(&self.dir).map_err(in_dir)?;
        let dir = self.dir.join("builds");
        let builds = Builds::new(dir.clone(), Source::googles().ok_or(BrowserError::NoBuild)?);
        let ensuring = builds.clone();
        let ensured = tokio::task::spawn_blocking(move || ensuring.ensure()).await;
        ensured.map_err(|e| UpdateError::Folder { path: dir, source: io::Error::other(e) })??;
        Ok(builds)
    }
}
