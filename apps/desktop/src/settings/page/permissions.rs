//! Settings' Permissions page, shown only where `HAS_PERMISSIONS`, so elsewhere there's no page rather than an empty
//! one.

use gpui_kit::assets::IconName as Lucide;

use super::{Body, Control, Page, PageId, Setting};
use crate::permissions::{HAS_PERMISSIONS, Permission};

pub(super) fn page(can_stop_hub: bool) -> Option<Page> {
    if !HAS_PERMISSIONS {
        return None;
    }
    let settings = Permission::ALL.into_iter().map(|permission| Setting {
        name: permission.name(),
        does: permission.does(can_stop_hub),
        control: Control::Permission(permission),
        status_box: None,
    });
    let body = Body::Settings(settings.collect());
    Some(Page { id: PageId::Permissions, name: "Permissions".into(), icon: Lucide::ShieldCheck, body })
}
