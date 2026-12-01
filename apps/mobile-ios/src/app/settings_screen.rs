//! Settings: what belongs to the phone rather than the hub, as `docs/spec/mobile.md` says. Its Voice section has
//! Dictation, with Ask first, On and Off, and the language it hears, then how its model stands, in the words every app
//! says it in. Choosing On on mobile data, before the model is here, asks whether to download it now.

use client_core::this_device::Choice;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Anchor, AnyElement, App, Context, ElementId, InteractiveElement as _, IntoElement, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window, div,
};
use look::{ButtonKind, Lined as _, RowSize, Shaped as _, Space, Type, Typeset as _};

use super::MobileApp;
use crate::{chrome, dictating, settings};

/// The buttons that open the choices, for tests to find them by.
pub const DICTATION: &str = "settings-dictation";
pub const LANGUAGE: &str = "settings-dictation-language";

/// What the footnote under Voice says, which is why the model is downloaded at all.
const HEARS_YOU_HERE: &str =
    "Dictation hears you on this iPhone, with a model that runs on it, so nothing you say leaves it.";

impl MobileApp {
    pub(super) fn settings_screen(window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let back = chrome::back().on_click(cx.listener(|app, _, _, cx| app.show_panel(None, cx)));
        let header = chrome::header("Settings".into(), None, Some(back), Vec::new(), window, cx);
        let bottom = crate::safe_area::insets(window, cx).safe_area.bottom;
        let body = v_flex()
            .id("settings")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .w_full()
            .p(Space::Large)
            .pb(bottom + Space::Large.size())
            .gap(Space::Small)
            .children(voice(cx));
        v_flex().size_full().child(header).child(body).into_any_element()
    }

    /// Dictation as the person chose it. On asks first whether to download the model on mobile data, when it would,
    /// and is on, waiting for Wi-Fi, until they answer.
    fn choose_dictation(&mut self, choice: Choice, cx: &mut Context<Self>) {
        settings::change(cx, |chosen| chosen.dictation = choice);
        if choice == Choice::On && dictating::would_wait_for_wifi(cx) {
            self.asking_to_download = true;
            cx.notify();
        }
    }

    /// Asks whether to download the model on mobile data now, or wait for Wi-Fi, which leaving it unanswered does.
    pub(super) fn download_sheet(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.asking_to_download {
            return None;
        }
        let size = client_ui::dictation_status::model_size();
        let asks = format!("This iPhone is on mobile data. Download dictation's model, {size}, now?");
        let wait = cx.listener(|app, _, _, cx| {
            app.asking_to_download = false;
            cx.notify();
        });
        let download = cx.listener(|app, _, _, cx| {
            app.asking_to_download = false;
            dictating::download_on_mobile_data(cx);
            cx.notify();
        });
        let sheet = look::action_sheet(asks)
            .choice("download-now", "Download now", download)
            .cancel_says("Wait for Wi-Fi")
            .on_cancel(wait)
            .clear(crate::safe_area::insets(window, cx).safe_area.bottom);
        Some(sheet.into_any_element())
    }
}

/// Voice: Dictation and its language, how its model stands, and why it's here at all. Only once the app holds
/// dictation, which it does once it starts.
fn voice(cx: &mut Context<MobileApp>) -> Vec<AnyElement> {
    if !dictating::is_held(cx) {
        return Vec::new();
    }
    let colors = look::colors(cx);
    let chosen = settings::get(cx).clone();
    let heading = div().typeset(Type::Detail).text_color(colors.text_faint).child("Voice");
    let this = cx.weak_entity();
    let choose = move |choice: Choice, cx: &mut App| {
        let _ = this.update(cx, |app, cx| app.choose_dictation(choice, cx));
    };
    let mut rows = vec![row("Dictation", DICTATION, chosen.dictation.label().into(), cx, move |menu, _, _| {
        Choice::ALL.into_iter().fold(menu, |menu, choice| {
            let choose = choose.clone();
            let item = look::menu_row(choice.label()).chosen(choice == chosen.dictation);
            menu.row(item.on_choose(move |_, cx| choose(choice, cx)))
        })
    })];
    let runs_here = dictating::runs_here(cx);
    if runs_here && chosen.dictation != Choice::Off {
        let language = chosen.dictation_language;
        rows.push(row("Language", LANGUAGE, language.name().into(), cx, move |menu, _, _| {
            let menu = dictation::Language::ALL.into_iter().fold(menu, |menu, each| {
                let item = look::menu_row(each.name()).chosen(each == language);
                menu.row(item.on_choose(move |_, cx| settings::change(cx, |chosen| chosen.dictation_language = each)))
            });
            menu.scrolls()
        }));
    }
    let rows = rows.into_iter().enumerate().map(|(at, row)| div().when(at > 0, |d| d.line_over(cx)).child(row));
    let rows = v_flex().w_full().corners(look::Corner::Card).bg(colors.inset).children(rows);
    let status = dictating::status_box(cx).map(|status| status.draw(cx));
    let not_deleted = dictating::not_deleted(cx).map(chrome::error);
    let footnote = div().typeset(Type::Detail).text_color(colors.text_faint).child(HEARS_YOU_HERE);
    [Some(heading.into_any_element()), Some(rows.into_any_element()), status, not_deleted]
        .into_iter()
        .flatten()
        .chain([footnote.into_any_element()])
        .collect()
}

/// A row of Voice: what it sets, and what's chosen, which opens a menu of the choices.
fn row(
    name: &'static str,
    id: &'static str,
    chosen: SharedString,
    cx: &App,
    menu: impl Fn(look::Menu, &mut Window, &mut App) -> look::Menu + 'static,
) -> AnyElement {
    let button = look::button(ElementId::Name(id.into()), ButtonKind::Quiet, chrome::TAPPED, chosen)
        .accessibility_label(name)
        .menu(Anchor::TopRight, menu);
    h_flex()
        .w_full()
        .h(RowSize::Large.height())
        .pl(Space::Large)
        .pr(Space::Small)
        .justify_between()
        .typeset(Type::Body)
        .text_color(look::colors(cx).text)
        .child(name)
        .child(button)
        .into_any_element()
}
