use std::rc::Rc;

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

/// Register a local saver for both interactive and native Quit.
pub(crate) fn saving_before_quitting(saved: impl Fn(&mut App) -> Option<flume::Receiver<()>> + 'static, cx: &mut App) {
    crate::app::watch_quit(cx);
    cx.default_global::<Savers>().0.push(Rc::new(saved));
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
