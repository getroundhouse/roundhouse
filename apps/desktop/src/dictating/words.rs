use gpui_kit::App;

use super::deleting;
use super::readiness::HERE;
use client_ui::StatusBox;
use client_ui::dictation_model;
use client_ui::dictation_status::{self, Here};

pub(crate) fn status_box(cx: &App) -> Option<StatusBox> {
    let cant_run = needs_newer_macos();
    let here =
        Here { name: HERE, cant_run: &cant_run, retry: dictation_model::retry, delete: deleting::delete_the_model };
    dictation_status::status_box(&dictation_model::dictating(cx).model, &here)
}

pub(super) fn needs_newer_macos() -> String {
    format!("It needs macOS {} or later.", dictation::nemotron::OLDEST_MACOS)
}
