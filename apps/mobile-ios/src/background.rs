//! Time iOS gives an app in the background to finish what it's doing, before it suspends it.

/// Each call asks iOS to keep the app running in the background until what it gives is dropped, or until iOS says
/// the time it gives is up. Call this on the main thread, and what it gives on any.
#[cfg(target_os = "ios")]
pub(crate) fn keep_running(name: &'static str) -> impl Fn() -> Option<ios::Running> + Send + Sync + 'static {
    let app = objc2::MainThreadMarker::new()
        .map(|main_thread| ios::Application(objc2_ui_kit::UIApplication::sharedApplication(main_thread)));
    move || app.as_ref()?.begin(name)
}

/// Off iOS, nothing suspends the app in the background, so there's no time to ask for.
#[cfg(not(target_os = "ios"))]
pub(crate) fn keep_running(_: &'static str) -> impl Fn() + Send + Sync + 'static {
    || {}
}

#[cfg(target_os = "ios")]
mod ios {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use block2::RcBlock;
    use objc2::rc::Retained;
    use objc2_foundation::NSString;
    use objc2_ui_kit::{UIApplication, UIBackgroundTaskIdentifier, UIBackgroundTaskInvalid};

    #[derive(Clone)]
    pub(super) struct Application(pub(super) Retained<UIApplication>);

    // SAFETY: the only methods called through it begin and end a background task, which UIKit's header marks
    // NS_SWIFT_NONISOLATED, as safe on any thread, and iOS keeps the app's UIApplication for as long as it runs.
    unsafe impl Send for Application {}
    // SAFETY: as for `Send`.
    unsafe impl Sync for Application {}

    pub(crate) struct Running {
        app: Application,
        task: Arc<AtomicUsize>,
    }

    impl Application {
        /// `None` if iOS gives no time.
        pub(super) fn begin(&self, name: &str) -> Option<Running> {
            let task = Arc::new(AtomicUsize::new(invalid()));
            let (app, ends) = (self.clone(), Arc::clone(&task));
            // As the time runs out, iOS calls this, and stops the app if a task it began hasn't ended once it returns.
            let time_is_up = RcBlock::new(move || end(&app, &ends));
            let name = NSString::from_str(name);
            let begun = self.0.beginBackgroundTaskWithName_expirationHandler(Some(&name), Some(&*time_is_up));
            if begun == invalid() {
                return None;
            }
            task.store(begun, Ordering::SeqCst);
            Some(Running { app: self.clone(), task })
        }
    }

    impl Drop for Running {
        fn drop(&mut self) {
            end(&self.app, &self.task);
        }
    }

    /// Whichever comes first ends it, and the other finds it ended.
    fn end(app: &Application, task: &AtomicUsize) {
        let task = task.swap(invalid(), Ordering::SeqCst);
        if task != invalid() {
            app.0.endBackgroundTask(task);
        }
    }

    fn invalid() -> UIBackgroundTaskIdentifier {
        // SAFETY: UIKit defines it as a constant.
        unsafe { UIBackgroundTaskInvalid }
    }
}
