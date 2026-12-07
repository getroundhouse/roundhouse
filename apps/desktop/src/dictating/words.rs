use gpui_kit::App;

use super::deleting;
use crate::names::HERE;
use client_ui::StatusBox;
use client_ui::dictation_model;
use client_ui::dictation_status::{self, Here};

pub(crate) fn status_box(cx: &App) -> Option<StatusBox> {
    let here = Here { name: HERE, retry: dictation_model::retry, delete: deleting::delete_the_model };
    dictation_status::status_box(&dictation_model::dictating(cx).model, &here)
}
