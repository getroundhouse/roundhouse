//! The center aborts an app that isn't run from its bundle, as a build from a checkout isn't, so nothing here touches
//! it then.

use std::ptr::NonNull;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::Bool;
use objc2_foundation::{NSBundle, NSError};
use objc2_user_notifications::{
    UNAuthorizationOptions, UNAuthorizationStatus, UNNotificationSetting, UNNotificationSettings,
    UNUserNotificationCenter,
};

use super::super::{Badges, Standing};

fn center() -> Option<Retained<UNUserNotificationCenter>> {
    NSBundle::mainBundle().bundleIdentifier()?;
    Some(UNUserNotificationCenter::currentNotificationCenter())
}

async fn allowed() -> Option<(UNAuthorizationStatus, UNNotificationSetting)> {
    asked_what_is_allowed()?.recv_async().await.ok()
}

/// Apart from the wait, so nothing of Objective-C's, which can't go between threads, is held across it.
fn asked_what_is_allowed() -> Option<flume::Receiver<(UNAuthorizationStatus, UNNotificationSetting)>> {
    let center = center()?;
    let (send, said) = flume::bounded(1);
    let block = RcBlock::new(move |settings: NonNull<UNNotificationSettings>| {
        // SAFETY: the center hands the block settings it keeps alive until the block returns.
        let settings = unsafe { settings.as_ref() };
        let _ = send.try_send((settings.authorizationStatus(), settings.badgeSetting()));
    });
    center.getNotificationSettingsWithCompletionHandler(&block);
    Some(said)
}

/// How notifications stand. Provisional and ephemeral ones are allowed, quietly or for a while.
pub(super) async fn standing() -> Standing {
    match allowed().await {
        Some((UNAuthorizationStatus::NotDetermined, _)) => Standing::NotAsked,
        Some((UNAuthorizationStatus::Denied, _)) => Standing::Off,
        Some(_) => Standing::Allowed,
        None => Standing::Unknown,
    }
}

/// Once notifications are allowed, the system grants the badge without asking the person.
pub(super) async fn ask() -> bool {
    let Some(answer) = asked() else { return false };
    answer.recv_async().await.unwrap_or(false)
}

/// Apart from the wait, as `asked_what_is_allowed` is.
fn asked() -> Option<flume::Receiver<bool>> {
    let center = center()?;
    let (send, said) = flume::bounded(1);
    let block = RcBlock::new(move |granted: Bool, _: *mut NSError| {
        let _ = send.try_send(granted.as_bool());
    });
    let wanted = UNAuthorizationOptions::Alert | UNAuthorizationOptions::Sound | UNAuthorizationOptions::Badge;
    center.requestAuthorizationWithOptions_completionHandler(wanted, &block);
    Some(said)
}

/// Asks for the badge, only if it was never asked for, as GPUI's own request leaves it. One the person turned off is
/// left off.
pub(super) async fn ask_for_badges() -> Badges {
    let Some((status, badge)) = allowed().await else { return Badges::Settled };
    let allowed = matches!(status, UNAuthorizationStatus::Authorized | UNAuthorizationStatus::Provisional);
    if !allowed {
        Badges::NotYet
    } else if badge != UNNotificationSetting::NotSupported {
        Badges::Settled
    } else if ask().await {
        Badges::Granted
    } else {
        Badges::NotYet
    }
}

pub(super) fn settings_page() -> Option<String> {
    let bundle = NSBundle::mainBundle().bundleIdentifier()?;
    Some(format!("x-apple.systempreferences:com.apple.Notifications-Settings.extension?id={bundle}"))
}
