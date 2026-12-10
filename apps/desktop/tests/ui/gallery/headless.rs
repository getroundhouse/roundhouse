//! The `headless` crate's drawing, with the app's own icons, failing the test on GPUI's error.

#![cfg(test)]

use std::sync::Arc;

pub(crate) use ::headless::Pointer;
use gpui_kit::{Context, ElementId, HeadlessAppContext, Pixels, PlatformTextSystem, Render, Size, Window};

use super::capture::Picture;

pub(crate) fn app(text_system: &Arc<dyn PlatformTextSystem>) -> HeadlessAppContext {
    ::headless::app(look::Combination::COMPUTER, text_system, desktop::Assets)
}

pub(crate) fn draw<V: Render>(
    cx: &mut HeadlessAppContext,
    size: Size<Pixels>,
    view: impl FnOnce(&mut Context<V>) -> V + 'static,
) -> Picture {
    ::headless::draw(cx, size, view).unwrap()
}

pub(crate) fn draw_at<V: Render>(
    cx: &mut HeadlessAppContext,
    size: Size<Pixels>,
    scale: Option<f32>,
    view: impl FnOnce(&mut Context<V>) -> V + 'static,
) -> Picture {
    ::headless::draw_at(cx, size, scale, view).unwrap()
}

pub(crate) fn draw_and_measure<V: Render, T>(
    cx: &mut HeadlessAppContext,
    size: Size<Pixels>,
    scale: Option<f32>,
    view: impl FnOnce(&mut Context<V>) -> V + 'static,
    measure: impl FnOnce(&Window) -> T,
) -> (Picture, T) {
    ::headless::draw_and_measure(cx, size, scale, view, measure).unwrap()
}

pub(crate) fn draw_pointing<V: Render, T>(
    cx: &mut HeadlessAppContext,
    size: Size<Pixels>,
    scale: Option<f32>,
    view: impl FnOnce(&mut Context<V>) -> V + 'static,
    pointed: &[(ElementId, Pointer)],
    measure: impl FnOnce(&Window) -> T,
) -> (Picture, T) {
    ::headless::draw_pointing(cx, size, scale, view, pointed, measure).unwrap()
}
