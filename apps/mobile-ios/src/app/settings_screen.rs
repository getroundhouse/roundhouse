use client_core::this_device::Choice;
use dictation_ui::inputs;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Anchor, AnyElement, App, Context, ElementId, InteractiveElement as _, IntoElement, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window, div,
};
use look::{ButtonKind, Lined as _, RowSize, Shaped as _, Space, Type, Typeset as _};

use super::MobileApp;
use crate::{chrome, dictating, settings};

pub const DICTATION: &str = "settings-dictation";
pub const PAUSE_MEDIA: &str = "settings-pause-media";
pub const LANGUAGE: &str = "settings-dictation-language";

const HEARS_YOU_HERE: &str =
    "Dictation hears you on this iPhone, with a model that runs on it, so nothing you say leaves it.";

impl MobileApp {
    pub(super) fn settings_screen(window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let back = chrome::back(cx, |app, _, cx| app.show_panel(None, cx));
        let header = chrome::header("Settings".into(), None, Some(&back), Vec::new(), window, cx);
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
            .children(voice(window, cx))
            .child(client_ui::performance::setting(
                window,
                cx,
                cx.listener(|app, _, window, cx| {
                    app.show_panel(None, cx);
                    client_ui::performance::show(window);
                }),
            ));
        back.by_swiping(crate::safe_area::screen(window, cx)).child(header).child(body).into_any_element()
    }

    /// The sheet asking to download dictation's model, over whatever screen is in front, since the composer's sheet
    /// asks it as Settings does.
    pub(super) fn download_sheet(window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !dictating::asking(cx) {
            return None;
        }
        let size = client_ui::dictation_status::model_size();
        let asks = format!("This iPhone is on mobile data. Download dictation's model, {size}, now?");
        let sheet = look::action_sheet(asks)
            .choice("download-now", "Download now", |_, _, cx| dictating::answer(true, cx))
            .cancel_says("Wait for Wi-Fi")
            .on_cancel(|_, _, cx| dictating::answer(false, cx))
            .clear(crate::safe_area::insets(window, cx).safe_area.bottom);
        Some(sheet.into_any_element())
    }
}

fn voice(window: &Window, cx: &mut Context<MobileApp>) -> Vec<AnyElement> {
    if !dictating::is_held(cx) {
        return Vec::new();
    }
    let colors = look::colors(cx);
    let chosen = settings::get(cx).clone();
    let heading = div().typeset(Type::Detail, window).text_color(colors.text_faint).child("Voice");
    let mut rows = vec![row("Dictation", DICTATION, chosen.dictation.label().into(), window, cx, move |menu, _, _| {
        Choice::ALL.into_iter().fold(menu, |menu, choice| {
            let item = look::menu_row(choice.label()).chosen(choice == chosen.dictation);
            menu.row(item.on_choose(move |_, cx| dictating::choose(choice, cx)))
        })
    })];
    let runs_here = dictating::runs_here(cx);
    if runs_here && chosen.dictation != Choice::Off {
        let mic = chosen.dictation_microphone.map_or_else(|| inputs::DEFAULT.into(), |mic| mic.name.into());
        rows.push(row("Microphone", inputs::INPUT, mic, window, cx, |menu, window, cx| {
            settings::INPUTS.menu(menu, window, cx)
        }));
        let language = chosen.dictation_language;
        rows.push(row("Language", LANGUAGE, language.name().into(), window, cx, move |menu, _, _| {
            let menu = dictation::Language::ALL.into_iter().fold(menu, |menu, each| {
                let item = look::menu_row(each.name()).chosen(each == language);
                menu.row(item.on_choose(move |_, cx| settings::change(cx, |chosen| chosen.dictation_language = each)))
            });
            menu.scrolls()
        }));
        let label = "Pause media while dictating";
        let pause = look::toggle(PAUSE_MEDIA, chosen.pause_media_while_dictating)
            .accessibility_label(label)
            .on_flip(|on, _, cx| settings::change(cx, |chosen| chosen.pause_media_while_dictating = *on));
        rows.push(line(label, div().pr(Space::Small).child(pause), window, cx));
    }
    let rows = rows.into_iter().enumerate().map(|(at, row)| div().when(at > 0, |d| d.line_over(cx)).child(row));
    let rows = v_flex().w_full().corners(look::Corner::Card).bg(colors.inset).children(rows);
    let status = dictating::status_box(cx).map(|status| status.draw(window, cx));
    let not_deleted = dictating::not_deleted(cx).map(|said| chrome::error(said).into_any_element());
    let footnote = div().typeset(Type::Detail, window).text_color(colors.text_faint).child(HEARS_YOU_HERE);
    [Some(heading.into_any_element()), Some(rows.into_any_element()), status, not_deleted]
        .into_iter()
        .flatten()
        .chain([footnote.into_any_element()])
        .collect()
}

fn row(
    name: &'static str,
    id: &'static str,
    chosen: SharedString,
    window: &Window,
    cx: &App,
    menu: impl Fn(look::Menu, &mut Window, &mut App) -> look::Menu + 'static,
) -> AnyElement {
    let button = look::button(ElementId::Name(id.into()), ButtonKind::Quiet, chrome::TAPPED, chosen)
        .accessibility_label(name)
        .gives_way()
        .menu(Anchor::TopRight, menu);
    line(name, button, window, cx)
}

fn line(name: &'static str, control: impl IntoElement, window: &Window, cx: &App) -> AnyElement {
    h_flex()
        .w_full()
        .h(RowSize::Large.height(window))
        .pl(Space::Large)
        .pr(Space::Small)
        .justify_between()
        .typeset(Type::Body, window)
        .text_color(look::colors(cx).text)
        .child(name)
        .child(control)
        .into_any_element()
}
