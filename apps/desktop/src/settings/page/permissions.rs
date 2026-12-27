//! Settings' Permissions page, shown only where `HAS_PERMISSIONS`, so elsewhere there's no page rather than an empty
//! one.

use gpui_kit::assets::IconName as Lucide;

use super::{Body, Control, Page, PageId, Setting};
use crate::permissions::{HAS_PERMISSIONS, Permission};

const ABOUT: &str = "What macOS lets the Roundhouse app do. Agents’ permissions are under Hub settings.";

pub(super) fn page() -> Option<Page> {
    if !HAS_PERMISSIONS {
        return None;
    }
    let settings = Permission::APPS_OWN.into_iter().map(|permission| setting(permission, false)).collect();
    let body = Body::Settings { about: Some(ABOUT.into()), settings };
    Some(Page { id: PageId::Permissions, name: "Permissions".into(), icon: Lucide::ShieldCheck, body })
}

pub(super) fn setting(permission: Permission, can_stop_hub: bool) -> Setting {
    Setting {
        name: permission.name(),
        does: permission.does(can_stop_hub),
        control: Control::Permission(permission),
        status_box: None,
    }
}
