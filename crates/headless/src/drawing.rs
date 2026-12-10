use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Bounds, Context, ElementId, HeadlessAppContext, InputEvent as _,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, PlatformInput, Render, Size, Window,
    WindowBounds, WindowOptions, point, px,
};
use image::{RgbaImage, imageops};

use crate::error::Error;
use crate::picture::Picture;

/// Drawn twice, since one that changes from one frame to the next, such as by moving, can't match from run to run.
pub fn draw<V: Render>(
    cx: &mut HeadlessAppContext,
    size: Size<Pixels>,
    view: impl FnOnce(&mut Context<V>) -> V + 'static,
) -> Result<Picture, Error> {
    draw_at(cx, size, None, view)
}

/// The picture stays as big as it is at the app's scale, with what's drawn at a smaller scale in its top left corner.
pub fn draw_at<V: Render>(
    cx: &mut HeadlessAppContext,
    size: Size<Pixels>,
    scale: Option<f32>,
    view: impl FnOnce(&mut Context<V>) -> V + 'static,
) -> Result<Picture, Error> {
    Ok(draw_and_measure(cx, size, scale, view, |_| ())?.0)
}

pub fn draw_and_measure<V: Render, T>(
    cx: &mut HeadlessAppContext,
    size: Size<Pixels>,
    scale: Option<f32>,
    view: impl FnOnce(&mut Context<V>) -> V + 'static,
    measure: impl FnOnce(&Window) -> T,
) -> Result<(Picture, T), Error> {
    draw_pointing(cx, size, scale, view, &[], measure)
}

/// Lays the view out once, with no picture taken, for what only its layout says, such as how big it is.
pub fn measure<V: Render, T>(
    cx: &mut HeadlessAppContext,
    size: Size<Pixels>,
    view: impl FnOnce(&mut Context<V>) -> V + 'static,
    measure: impl FnOnce(&Window) -> T,
) -> Result<T, Error> {
    let handle = open(cx, size, None, view)?;
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| window.render_frame(cx)).map_err(Error::gpui("lay it out"))?;
    let measured = cx.update_window(handle, |_, window, _| measure(window)).map_err(Error::gpui("measure it"))?;
    close(cx, handle)?;
    Ok(measured)
}

#[derive(Clone, Copy)]
pub enum Pointer {
    Over,
    Pressing,
}

/// Each of `pointed` is pointed at or pressed for real, one at a time, and its box is taken from that picture into the
/// one with nothing under the pointer.
pub fn draw_pointing<V: Render, T>(
    cx: &mut HeadlessAppContext,
    size: Size<Pixels>,
    scale: Option<f32>,
    view: impl FnOnce(&mut Context<V>) -> V + 'static,
    pointed: &[(ElementId, Pointer)],
    measure: impl FnOnce(&Window) -> T,
) -> Result<(Picture, T), Error> {
    let handle = open(cx, size, scale, view)?;
    let (first, mut image) = (frame(cx, handle)?, frame(cx, handle)?);
    let mut settled = first == image;
    for (id, pointer) in pointed {
        let Pointed { once, twice, cut } = pointing(cx, handle, id, *pointer)?;
        settled &= once == twice;
        let (x, y, width, height) = cut;
        imageops::replace(&mut image, &*imageops::crop_imm(&twice, x, y, width, height), x.into(), y.into());
    }
    let measured = cx.update_window(handle, |_, window, _| measure(window)).map_err(Error::gpui("measure it"))?;
    close(cx, handle)?;
    Ok((Picture { image, settled }, measured))
}

fn open<V: Render>(
    cx: &mut HeadlessAppContext,
    size: Size<Pixels>,
    scale: Option<f32>,
    view: impl FnOnce(&mut Context<V>) -> V + 'static,
) -> Result<AnyWindowHandle, Error> {
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(point(px(0.0), px(0.0)), size))),
        focus: false,
        show: false,
        ..Default::default()
    };
    // The reach `app` gave the theme, which is the process's.
    let build = |window: &mut Window, cx: &mut App| {
        look::Reach::now().give_to(window);
        cx.new(view)
    };
    let handle: AnyWindowHandle =
        cx.update(|cx| cx.open_window(options, build)).map_err(Error::gpui("open the window"))?.into();
    if let Some(scale) = scale {
        cx.update_window(handle, |_, window, _| window.set_scale_factor(scale))
            .map_err(Error::gpui("set its scale"))?;
    }
    Ok(handle)
}

fn close(cx: &mut HeadlessAppContext, handle: AnyWindowHandle) -> Result<(), Error> {
    cx.update_window(handle, |_, window, _| window.remove_window()).map_err(Error::gpui("close the window"))?;
    cx.run_until_parked();
    Ok(())
}

fn frame(cx: &mut HeadlessAppContext, handle: AnyWindowHandle) -> Result<RgbaImage, Error> {
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| window.render_frame(cx)).map_err(Error::gpui("draw a frame"))?;
    cx.capture_screenshot(handle).map_err(Error::gpui("take the picture"))
}

/// The pictures taken twice with something under the pointer.
struct Pointed {
    once: RgbaImage,
    twice: RgbaImage,
    /// Its box in them, in pixels, as `(x, y, width, height)`.
    cut: (u32, u32, u32, u32),
}

fn pointing(
    cx: &mut HeadlessAppContext,
    handle: AnyWindowHandle,
    id: &ElementId,
    pointer: Pointer,
) -> Result<Pointed, Error> {
    // Nowhere a sheet draws anything that takes the pointer: its top left corner, in its margin.
    let away = point(px(1.0), px(1.0));
    let send = |cx: &mut HeadlessAppContext, event: PlatformInput| {
        cx.update_window(handle, |_, window, cx| window.dispatch_event(event, cx)).map_err(Error::gpui("point at it"))
    };
    let found = cx
        .update_window(handle, |_, window, _| {
            let bounds = window.try_find(id.clone())?.bounds();
            Some((bounds.center(), in_pixels(bounds, window.scale_factor())))
        })
        .map_err(Error::gpui("find what to point at"))?;
    let (middle, cut) = found.ok_or_else(|| Error::NotDrawn(id.clone()))?;
    send(cx, MouseMoveEvent { position: middle, ..Default::default() }.to_platform_input())?;
    if let Pointer::Pressing = pointer {
        let press =
            MouseDownEvent { button: MouseButton::Left, position: middle, click_count: 1, ..Default::default() };
        send(cx, press.to_platform_input())?;
    }
    let (once, twice) = (frame(cx, handle)?, frame(cx, handle)?);
    // Let go away from it, so nothing is clicked, and leave the pointer where it's over nothing.
    if let Pointer::Pressing = pointer {
        let held = MouseMoveEvent { position: away, pressed_button: Some(MouseButton::Left), ..Default::default() };
        send(cx, held.to_platform_input())?;
        let release = MouseUpEvent { button: MouseButton::Left, position: away, click_count: 1, ..Default::default() };
        send(cx, release.to_platform_input())?;
    }
    send(cx, MouseMoveEvent { position: away, ..Default::default() }.to_platform_input())?;
    Ok(Pointed { once, twice, cut })
}

/// Taking in every pixel it reaches into.
fn in_pixels(bounds: Bounds<Pixels>, scale: f32) -> (u32, u32, u32, u32) {
    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a box inside a sheet's window")]
    let to = |points: Pixels, rounding: fn(f32) -> f32| rounding(f32::from(points) * scale) as u32;
    let (left, top) = (to(bounds.left(), f32::floor), to(bounds.top(), f32::floor));
    (left, top, to(bounds.right(), f32::ceil) - left, to(bounds.bottom(), f32::ceil) - top)
}
