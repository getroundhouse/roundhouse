//! Pictures set out for an agent to read as one: side by side or one under another, each under what it's called, or one
//! with marks over it that say what's where. It's drawn by the app's engine, as a board is, so its words are set as the
//! board's are.

use std::sync::Arc;

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    AnyElement, Bounds, Context, ElementId, HeadlessAppContext, InteractiveElement as _, IntoElement,
    ParentElement as _, Pixels, Render, RenderImage, SharedString, Size, Styled as _, TestSupportExt as _, Window, div,
    img, px, size,
};
use image::{Frame, RgbaImage};
use look::{Space, Type, Typeset as _};

use super::error::RenderError;

/// What's drawn, which the window is measured by.
const DRAWN: &str = "sheet";
/// What a sheet is laid out in to learn its size, wider than any sheet an agent reads whole.
const MEASURING: Size<Pixels> = Size { width: px(4096.0), height: px(1024.0) };

#[derive(Clone)]
pub(super) struct Sheet {
    pub shown: Vec<Shown>,
    /// One under another, rather than side by side.
    pub down: bool,
}

/// One picture on a sheet.
#[derive(Clone)]
pub(super) struct Shown {
    /// What it's called, set over it.
    pub label: Option<String>,
    /// `None` leaves its room empty, for a sheet that's only measured.
    pub picture: Option<Arc<RenderImage>>,
    /// How big it's drawn, in points.
    pub size: Size<Pixels>,
    pub marks: Vec<Mark>,
}

/// A box drawn over a picture, with what's in it called by `label` at its top left.
#[derive(Clone)]
pub(super) struct Mark {
    pub label: String,
    /// In points from the picture's top left.
    pub bounds: Bounds<Pixels>,
}

impl Sheet {
    /// How big it is once it's laid out, in points.
    pub(super) fn measured(&self, cx: &mut HeadlessAppContext) -> Result<Size<Pixels>, RenderError> {
        let sheet = self.clone();
        let found = headless::measure(
            cx,
            MEASURING,
            move |_: &mut Context<Sheet>| sheet,
            |window| window.try_find(ElementId::Name(DRAWN.into())).map(|found| found.bounds()),
        )?;
        Ok(found.ok_or(RenderError::NotLaidOut)?.size)
    }

    pub(super) fn drawn(self, cx: &mut HeadlessAppContext) -> Result<RgbaImage, RenderError> {
        let measured = self.measured(cx)?;
        let window = size(measured.width.ceil(), measured.height.ceil());
        let picture = headless::draw(cx, window, move |_: &mut Context<Sheet>| self)?;
        if picture.settled { Ok(picture.image) } else { Err(RenderError::Unsettled) }
    }
}

/// The picture as GPUI takes one, with its pixels as blue, green, red and alpha, though the image crate's type for them
/// says red first.
pub(super) fn picture(mut image: RgbaImage) -> Arc<RenderImage> {
    let raw: &mut [u8] = image.as_mut();
    for pixel in raw.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    Arc::new(RenderImage::new(vec![Frame::new(image)]))
}

impl Render for Sheet {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = look::colors(cx).clone();
        // Pictures with names are set apart on the board's ground. One alone is the whole of the sheet.
        let named = self.shown.iter().any(|shown| shown.label.is_some());
        let columns = self.shown.iter().map(|shown| {
            let over = shown.marks.iter().flat_map(|mark| {
                let (left, top) = (mark.bounds.left(), mark.bounds.top());
                let edge = div().absolute().left(left).top(top).w(mark.bounds.size.width).h(mark.bounds.size.height);
                let name = div().absolute().left(left).top(top).px(Space::XSmall).bg(colors.main);
                let name = name.typeset(Type::Detail, window).text_color(colors.on_main).child(words(&mark.label));
                [edge.border_1().border_color(colors.brand).into_any_element(), name.into_any_element()]
            });
            let room = div().relative().flex_none().w(shown.size.width).h(shown.size.height);
            let drawn: Option<AnyElement> = shown
                .picture
                .clone()
                .map(|picture| img(picture).w(shown.size.width).h(shown.size.height).flex_none().into_any_element());
            v_flex()
                .flex_none()
                .gap(Space::Small)
                .when_some(shown.label.as_ref(), |column, label| {
                    column.child(div().typeset(Type::Body, window).text_color(colors.text).child(words(label)))
                })
                .child(room.children(drawn).children(over))
        });
        let sheet = if self.down { v_flex().items_start() } else { h_flex().items_start() };
        let sheet = sheet.gap(Space::XLarge).when(named, |sheet| sheet.p(Space::Large));
        let measured = div().id(ElementId::Name(DRAWN.into())).test_support().flex_none();
        // Laid out in a row, so it's as wide as it needs, however wide the window it's measured in. On the board's
        // ground, which shows where its words end part of the way through a point.
        h_flex().size_full().items_start().bg(colors.pane).child(measured.child(sheet.children(columns)))
    }
}

fn words(words: &str) -> SharedString {
    SharedString::from(words.to_string())
}
