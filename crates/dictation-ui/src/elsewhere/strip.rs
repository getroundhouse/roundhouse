//! The strip is another window of the app's, a panel above every other, that never takes focus from the app in front,
//! since it's opened without being made key, and every click goes through it.

use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Context, DisplayId, Entity, IntoElement, ParentElement as _, Render,
    Styled as _, Task, Window, WindowBackgroundAppearance, WindowBounds, WindowKind, WindowOptions, div, point, px,
    size,
};
use look::{CardKind, CardWidth, Typeset as _};

use super::other_apps::OtherApps;
use super::placing::{self, Rect};
use crate::fine_line::FineLine;

/// Dictating into another app is a computer's: the strip floats over a Mac's other apps.
pub(super) const AT: look::Reach = look::Reach::Desk;

/// How much of what's heard shows, from its end, so the newest words are always in sight.
const SHOWS_CHARACTERS: usize = 52;
/// The window's room around the card, for its shadow, which the window would otherwise cut off.
const AROUND: f32 = 16.0;
const SIZE: (f32, f32) = (380.0 + 2.0 * AROUND, 48.0 + 2.0 * AROUND);

pub struct Strip {
    line: Entity<FineLine>,
    words: String,
}

pub(crate) struct Floating {
    window: AnyWindowHandle,
    strip: Entity<Strip>,
}

/// Opens the strip by the field, or by the bottom of the main display where the field's place isn't known. The task
/// ends with it once its window is open.
pub(crate) fn open(
    field: Option<Rect>,
    levels: flume::Receiver<dictation::Level>,
    cx: &mut App,
) -> Option<Task<Option<Floating>>> {
    let apps = OtherApps::of(cx);
    let displays = (apps.displays)(cx);
    let (display, at) = placing::place(field, &displays, SIZE)?;
    let bounds = gpui_kit::Bounds::new(point(px(at.x), px(at.y)), size(px(at.width), px(at.height)));
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: None,
        focus: false,
        show: true,
        kind: WindowKind::PopUp,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        display_id: Some(DisplayId::new(u64::from(display))),
        window_background: WindowBackgroundAppearance::Transparent,
        ..WindowOptions::default()
    };
    let opened = gpui_kit::open_window(options, cx, move |window, cx| {
        (apps.float_apart)(window, cx);
        look::Combination::give_the_apps_to(window, cx);
        cx.new(|cx| {
            let line = cx.new(|cx| FineLine::new(cx));
            line.update(cx, |line, cx| line.listen(levels, cx));
            Strip { line, words: String::new() }
        })
    });
    Some(cx.spawn(async move |_| {
        let (window, strip) = opened
            .await
            .inspect_err(|error| tracing::warn!(name: "dictation.strip_unopened", %error, "Couldn't open the strip"))
            .ok()?;
        Some(Floating { window, strip })
    }))
}

impl Floating {
    pub(crate) fn strip(&self) -> Entity<Strip> {
        self.strip.clone()
    }

    pub(crate) fn close(self, cx: &mut App) {
        let _ = self.window.update(cx, |_, window, _| window.remove_window());
    }
}

impl Strip {
    pub(crate) fn show(&mut self, words: String, cx: &mut Context<Self>) {
        self.words = words;
        cx.notify();
    }

    pub(crate) fn disconnected(&mut self, cx: &mut Context<Self>) {
        self.line.update(cx, FineLine::hide);
        self.show("Choose a mic in Roundhouse Settings › Voice".into(), cx);
    }

    pub(crate) fn settle(&mut self, cx: &mut Context<Self>) {
        self.line.update(cx, FineLine::settle);
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn still(words: &str, cx: &mut Context<Self>) -> Self {
        let line = cx.new(|cx| FineLine::still(cx));
        Self { line, words: words.to_string() }
    }
}

impl Render for Strip {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = look::colors(cx);
        let skip = self.words.chars().count().saturating_sub(SHOWS_CHARACTERS);
        let words = match skip {
            0 => self.words.clone(),
            _ => format!("…{}", self.words.chars().skip(skip).collect::<String>()),
        };
        // A space that doesn't collapse keeps the line's height until a word is heard.
        let words = if words.is_empty() { "\u{a0}".to_string() } else { words };
        let card = look::card(CardKind::Over, CardWidth::Regular).child(
            div().typeset(look::Type::Body, window).text_color(colors.text_muted).whitespace_nowrap().child(words),
        );
        div().size_full().flex().items_center().justify_center().child(
            div().relative().child(card).child(
                div().absolute().size_full().top_0().left_0().child(FineLine::edge(&self.line, look::Corner::Card)),
            ),
        )
    }
}
