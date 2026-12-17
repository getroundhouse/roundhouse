//! It dictates once dictation is ready, and until then opens a popover, as `docs/spec/chats.md` says.

use client_core::this_device::Choice;
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::popover::Popover;
use gpui_kit::component::{Icon, h_flex};
use gpui_kit::{
    Anchor, AnyElement, App, Entity, IntoElement as _, ParentElement as _, Styled as _, Subscription, Window, div,
};
use look::Region;

use crate::settings::{change, get};
use crate::{HoldToDictate, dictating};

pub const MICROPHONE: &str = "dictate";
pub const TURN_ON: &str = "dictation-turn-on";
pub const HIDE: &str = "dictation-hide";

pub(crate) const INPUTS: dictation_ui::inputs::Picker = dictation_ui::inputs::Picker {
    saved: |cx| get(cx).dictation_microphone,
    select: |choice, cx| change(cx, |settings| settings.dictation_microphone = choice),
};

const TITLE: &str = "Dictation";

fn offer() -> String {
    format!(
        "Hold Space, or click the microphone, and say what you want to write. Dictation needs a model of {}, \
         downloaded once, which hears you on {}, so nothing you say leaves it.",
        client_ui::dictation_status::model_size(),
        crate::names::HERE
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Microphone {
    Dictates,
    Offers,
    /// Dictation is on and not ready.
    Stands,
}

/// `None` where dictation is off, or this machine can't run it or hasn't found out yet.
fn state(cx: &App) -> Option<Microphone> {
    if !dictating::runs_here(cx) {
        return None;
    }
    match get(cx).dictation {
        Choice::Off => None,
        Choice::AskFirst => Some(Microphone::Offers),
        Choice::On if dictating::ready(cx) => Some(Microphone::Dictates),
        Choice::On => Some(Microphone::Stands),
    }
}

/// Question answers use the attachment without drawing this button.
pub(crate) fn microphone(field: &Entity<dictation_ui::Field>, cx: &mut App) -> Option<AnyElement> {
    let underway = field.read(cx).is_dictating();
    let colors = look::colors(cx);
    let (label, icon) = match if underway { Microphone::Dictates } else { state(cx)? } {
        Microphone::Dictates => {
            if !underway && !field.read(cx).can_dictate(cx) {
                return None;
            }
            let label = if underway { "Stop dictating" } else { "Dictate" };
            let button =
                look::icon_button(MICROPHONE, look::ButtonKind::Borderless, look::ControlSize::Small, Lucide::Mic)
                    .on(underway)
                    .tooltip_with_action(label, &HoldToDictate, None);
            if !underway && let Some(name) = field.read(cx).missing_microphone() {
                return Some(replace_missing(button, field, name));
            }
            let field = field.downgrade();
            return Some(
                button
                    .accessibility_label(label)
                    .on_click(move |_, window, cx| {
                        let _ = field.update(cx, |field, cx| field.toggle(window, cx));
                    })
                    .into_any_element(),
            );
        }
        Microphone::Offers => ("Dictate", Icon::new(Lucide::Mic)),
        Microphone::Stands => ("Dictation isn't ready", Icon::new(Lucide::Mic).text_color(colors.text_faint)),
    };
    let button = look::icon_button(MICROPHONE, look::ButtonKind::Borderless, look::ControlSize::Small, icon)
        .accessibility_label(label)
        .tooltip(label);
    Some(
        Popover::new("dictation-popover")
            .anchor(Anchor::BottomRight)
            .appearance(false)
            .trigger(button)
            .content(|_, window, cx| popover(window, cx))
            .into_any_element(),
    )
}

/// Capture found that the selected input was gone. Open the menu on the button that asked to record.
fn replace_missing(button: look::Button, field: &Entity<dictation_ui::Field>, name: &str) -> AnyElement {
    let field = field.downgrade();
    let heading = format!("{name} is disconnected");
    Popover::new("replace-microphone")
        .anchor(Anchor::BottomRight)
        .appearance(false)
        .default_open(true)
        .overlay_closable(false)
        .trigger(button.accessibility_label("Choose another microphone"))
        .on_open_change(move |open, _, cx| {
            if !open {
                let _ = field.update(cx, dictation_ui::Field::close_microphones);
            }
        })
        .content(move |_, window, cx| {
            let heading = heading.clone();
            look::Menu::in_popover("replacement-inputs", window, cx, move |menu, window, cx| {
                let menu = menu.label(heading.clone()).label("Choose another microphone");
                INPUTS.menu(menu, window, cx)
            })
        })
        .into_any_element()
}

/// Kept while the popover is drawn, so it draws again as the model's download gets further, and only then.
struct FollowsTheDownload {
    _following: Subscription,
}

fn popover(window: &mut Window, cx: &mut App) -> AnyElement {
    window.use_keyed_state("dictation-card-follows", cx, |_, cx| FollowsTheDownload {
        _following: dictating::observe_progress(cx, |_, _| true),
    });
    let colors = look::colors(cx);
    let card = look::card(look::CardKind::Over, look::CardWidth::Regular)
        .region(Region::DictationCard)
        .heading(look::card_heading(TITLE));
    if get(cx).dictation != Choice::AskFirst {
        return card.children(dictating::status_box(cx).map(|status| status.in_popup(window, cx))).into_any_element();
    }
    let turn_on = look::button(TURN_ON, look::ButtonKind::Main, look::ControlSize::Regular, "Turn on")
        .on_click(|_, _, cx| change(cx, |settings| settings.dictation = Choice::On));
    let hide = look::button(HIDE, look::ButtonKind::Outlined, look::ControlSize::Regular, "Hide the microphone");
    let hide = hide.on_click(|_, _, cx| change(cx, |settings| settings.dictation = Choice::Off));
    card.under_heading(div().text_color(colors.text_muted).child(offer()))
        .child(h_flex().gap(look::Space::Small).child(turn_on).child(hide))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::offer;

    /// Each platform's, which a new model's files change.
    #[test]
    fn it_says_how_big_this_platforms_model_is_and_where_it_hears() {
        let says = if cfg!(target_os = "macos") {
            "a model of 0.6 GB, downloaded once, which hears you on this Mac"
        } else {
            "a model of 0.7 GB, downloaded once, which hears you on this computer"
        };

        assert!(offer().contains(says), "{}", offer());
    }
}
