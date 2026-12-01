use gpui_kit::{App, Global};

/// Has quitting wait for `saved`, so a change made just before is saved. Quitting gives this a moment.
pub(crate) fn saved_before_quitting<G: Global>(saved: fn(&G) -> flume::Receiver<()>, cx: &App) {
    cx.on_app_quit(move |cx| {
        let all_saved = cx.try_global::<G>().map(saved);
        async move {
            if let Some(all_saved) = all_saved {
                let _ = all_saved.recv_async().await;
            }
        }
    })
    .detach();
}
