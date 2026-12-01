//! Dictate in other apps, under Voice: holding the right Command key in another app dictates into its field while the
//! person has chosen it and dictation is on, as `docs/spec/settings.md` says. Turning it on asks for what it needs, and
//! the box under it says what's still missing. `dictation_ui` does the dictating.

use gpui_kit::App;
use gpui_kit::assets::IconName as Lucide;

use crate::permissions::{self, Permission, Standing};
use crate::settings::get;
use client_core::this_device::Choice;
use client_ui::{Action, StatusBox, Tone};

/// The box's, and its button's, for tests and a screen reader to find them by.
pub const STATUS: &str = "dictate-elsewhere-status";
pub const FIX: &str = "dictate-elsewhere-fix";

/// Has dictating into other apps follow the person's choices, and what the system allows. Once, as the app starts.
pub(super) fn start(cx: &mut App) {
    crate::settings::observe_in_app(cx, follow).detach();
    // The watch can start only once the person has let the app monitor input, which they do in System Settings.
    permissions::observe_in_app(cx, follow).detach();
    follow(cx);
}

fn follow(cx: &mut App) {
    let settings = get(cx);
    dictation_ui::dictate_elsewhere(
        dictation_ui::REACHES_OTHER_APPS && settings.dictate_elsewhere && settings.dictation == Choice::On,
        cx,
    );
}

/// Turns it on, or off, as its switch does, and on, has the system ask for what it needs that isn't allowed.
pub(crate) fn choose(on: bool, cx: &mut App) {
    crate::settings::change(cx, |settings| settings.dictate_elsewhere = on);
    if on {
        permissions::ask_unless_allowed(Permission::Accessibility, cx);
        permissions::ask_unless_allowed(Permission::InputMonitoring, cx);
    }
}

/// What's still missing while it's on, as a box, with what fixes it: dictation, then Accessibility, then Input
/// Monitoring.
pub(crate) fn status_box(cx: &App) -> Option<StatusBox> {
    let settings = get(cx);
    if !settings.dictate_elsewhere {
        return None;
    }
    let said = |lead: &str, detail: &str, action| StatusBox {
        id: STATUS,
        icon: Lucide::TriangleAlert,
        tone: Tone::Problem,
        lead: Some(lead.to_string().into()),
        detail: detail.to_string().into(),
        progress: None,
        action,
    };
    if settings.dictation != Choice::On {
        return Some(said("Dictation is off.", "Turn it on, above, to dictate in other apps.", None));
    }
    let fix = |permission: Permission, act: fn(&mut App)| {
        let label = match permissions::standing(permission, cx)? {
            Standing::NotAsked => "Allow…",
            Standing::Off => "Open System Settings",
            Standing::Allowed | Standing::Unknown => return None,
        };
        Some(Action { id: FIX, label, off: false, act })
    };
    if let Some(action) = fix(Permission::Accessibility, |cx| permissions::fix(Permission::Accessibility, cx)) {
        return Some(said("Needs Accessibility,", "to put what you say into other apps.", Some(action)));
    }
    let action = fix(Permission::InputMonitoring, |cx| permissions::fix(Permission::InputMonitoring, cx))?;
    Some(said("Needs Input Monitoring,", "to hear the right Command key in other apps.", Some(action)))
}
