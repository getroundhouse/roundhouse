use std::rc::Rc;
use std::time::Instant;

use gpui_kit::{App, Global};

/// Hears once something the app keeps on this device has saved everything asked of it so far, or `None` for one not
/// kept now. It may save first, as the window's place does.
type Saved = Rc<dyn Fn(&mut App) -> Option<flume::Receiver<()>>>;

/// Everything the app keeps on this device, which quitting waits for.
#[derive(Default)]
struct Savers(Vec<Saved>);

impl Global for Savers {}

/// Has quitting wait for `saved`, so a change made just before is saved.
pub(crate) fn saved_before_quitting<G: Global>(saved: fn(&G) -> flume::Receiver<()>, cx: &mut App) {
    saving_before_quitting(move |cx| cx.try_global::<G>().map(saved), cx);
}

/// Has quitting wait for what `saved` hears from. The app's own quit waits up to [`crate::timers::Timers::keeping`],
/// and the first sight of one also has a quit that skips it, such as from the Dock, wait for them for the fifth of a
/// second GPUI gives.
pub(crate) fn saving_before_quitting(saved: impl Fn(&mut App) -> Option<flume::Receiver<()>> + 'static, cx: &mut App) {
    if !cx.has_global::<Savers>() {
        cx.set_global(Savers::default());
        cx.on_app_quit(save_on_quit).detach();
    }
    cx.global_mut::<Savers>().0.push(Rc::new(saved));
}

fn save_on_quit(cx: &mut App) -> impl Future<Output = ()> + use<> {
    let by = crate::runtime::begin_shutdown_deadline(crate::timers::Timers::of(cx).keeping, cx);
    let all_saved = all_saved(cx);
    let runtime = crate::runtime::try_handle(cx);
    let executor = cx.background_executor().clone();
    async move {
        if let Some(runtime) = runtime {
            crate::runtime::wait_all_on(&runtime, all_saved, None, by).await;
        } else if by > Instant::now() {
            executor.spawn(async move { wait_until_saved(all_saved, by) }).await;
        }
    }
}

/// Tests can check whether the native save callback is ready on its first poll.
#[cfg(any(test, feature = "testing"))]
pub fn native_save(cx: &mut App) -> impl Future<Output = ()> + use<> {
    save_on_quit(cx)
}

/// Has quitting wait for what a test saves, as it does for what the app keeps.
#[cfg(any(test, feature = "testing"))]
pub fn quitting_waits_for(saved: impl Fn(&mut App) -> Option<flume::Receiver<()>> + 'static, cx: &mut App) {
    saving_before_quitting(saved, cx);
}

/// Each saver's word once what's been asked of it so far is saved.
pub(crate) fn all_saved(cx: &mut App) -> Vec<flume::Receiver<()>> {
    // Taken out first, since one may save, which needs the app.
    let savers = cx.try_global::<Savers>().map_or_else(Vec::new, |savers| savers.0.clone());
    savers.iter().filter_map(|saved| saved(cx)).collect()
}

/// Blocks until each of `saved` has been heard from or `by` has passed, so it's for one of the executor's threads.
pub(crate) fn wait_until_saved(saved: Vec<flume::Receiver<()>>, by: Instant) {
    for saved in saved {
        let _ = saved.recv_deadline(by);
    }
}
