use client_core::this_device::Choice;
use client_ui::dictation_model::dictating;
use gpui_kit::{App, AsyncApp};

use super::readiness::follow_the_choice;

/// Turns dictation off first if it's on. If the files can't all be deleted, the person is told why.
pub(super) fn delete_the_model(cx: &mut App) {
    if dictating(cx).model.is_deleting() {
        return;
    }
    if crate::settings::get(cx).dictation == Choice::On {
        crate::settings::change(cx, |settings| settings.dictation = Choice::Off);
        follow_the_choice(cx);
    }
    let Some(told) = dictating(cx).model.delete() else { return };
    cx.spawn(async move |cx: &mut AsyncApp| {
        let why = match told.recv_async().await {
            Ok(Ok(())) => return,
            Ok(Err(why)) => why.to_string(),
            Err(_) => "the thread deleting it stopped".to_string(),
        };
        cx.update(|cx| crate::asking::tell("Couldn't delete the model", format!("{why}."), cx));
    })
    .detach();
}
