//! A `join` waits for the media service's answer with no limit, so a service that never answers holds up only the
//! thread `dictation` pauses on, and the pauses after it.

use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session, GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows::core::HSTRING;

use crate::now_playing::{ASKED_EVERY, NowPlaying, PAUSE_SHOWS_WITHIN, wait_until_paused};

pub const PAUSES: bool = true;

pub struct Paused {
    manager: Manager,
    app: HSTRING,
}

/// `None` where nothing was paused, which is also where the media service didn't answer, or the session's app refused.
pub fn pause() -> Option<Paused> {
    let manager = Manager::RequestAsync().ok()?.join().ok()?;
    let (session, now) = current(&manager)?;
    let app = now.app_to_pause()?;
    if !session.TryPauseAsync().ok()?.join().ok()? {
        return None;
    }
    let now = || current(&manager).map(|(_, now)| now);
    wait_until_paused(&app, now, ASKED_EVERY, PAUSE_SHOWS_WITHIN);
    Some(Paused { manager, app })
}

pub fn play_again(Paused { manager, app }: Paused) {
    let Some((session, now)) = current(&manager) else { return };
    if now.plays_again(&app) {
        // Nothing more can be done where it refuses.
        let _ = session.TryPlayAsync().and_then(|played| played.join());
    }
}

fn current(manager: &Manager) -> Option<(Session, NowPlaying<HSTRING>)> {
    let session = manager.GetCurrentSession().ok()?;
    let status = session.GetPlaybackInfo().ok()?.PlaybackStatus().ok()?;
    let app = session.SourceAppUserModelId().ok()?;
    Some((session, NowPlaying { app: Some(app), playing: status == Status::Playing }))
}
