use super::pixels;
use crate::fan;
use crate::fan::{ASPECT, Fan};
use crate::mark::{LIGHT, light_on};
use gpui_kit::{
    App, Background, BorderStyle, Bounds, Corners, Edges, Hsla, IntoElement, Pixels, Styled, Window, canvas, fill,
    linear_color_stop, linear_gradient, point, px, quad, size,
};
use pixels::{Layout, OnPixels};

/// The two ways the icon can look. The app's own is `Working`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AppIconStyle {
    /// The fan at rest, as the brand is drawn in an empty state.
    Idle,
    /// The fan caught working, with the agent's white light partway across it, held still where a working mark has
    /// it moving.
    Working,
}

impl AppIconStyle {
    pub const ALL: [AppIconStyle; 2] = [AppIconStyle::Idle, AppIconStyle::Working];
}

/// The sizes macOS keeps a drawing of the icon for. It mostly picks the smallest with the pixels it needs, so on a
/// Retina display each is shown at up to half its pixels in points. The Dock is the exception, and uses the 256.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AppIconSize {
    Px16,
    Px32,
    Px64,
    Px128,
    Px256,
    Px512,
    Px1024,
}

impl AppIconSize {
    pub const ALL: [AppIconSize; 7] = [
        AppIconSize::Px16,
        AppIconSize::Px32,
        AppIconSize::Px64,
        AppIconSize::Px128,
        AppIconSize::Px256,
        AppIconSize::Px512,
        AppIconSize::Px1024,
    ];

    pub fn pixels(self) -> u16 {
        match self {
            AppIconSize::Px16 => 16,
            AppIconSize::Px32 => 32,
            AppIconSize::Px64 => 64,
            AppIconSize::Px128 => 128,
            AppIconSize::Px256 => 256,
            AppIconSize::Px512 => 512,
            AppIconSize::Px1024 => 1024,
        }
    }

    /// Each is tuned by eye at its size, with fewer rows as it shrinks so the dots stay big enough to see: the Dock
    /// shrinks the 256 to under half. Only the biggest have the pixels for nine rows of fine dots. Below 128 the fan's
    /// own shape would blur, so it's drawn on whole pixels instead, with the dots as far apart as keeps a pixel clear
    /// around each.
    pub(super) fn drawing(self) -> Drawing {
        match self {
            AppIconSize::Px16 => {
                Drawing::OnPixels(OnPixels { inset: 1., rows: 2, dot: 1., spacing: 2.5, hub: 2., ring: None })
            }
            AppIconSize::Px32 => {
                Drawing::OnPixels(OnPixels { inset: 3., rows: 2, dot: 2., spacing: 3.7, hub: 2., ring: None })
            }
            AppIconSize::Px64 => {
                Drawing::OnPixels(OnPixels { inset: 6., rows: 3, dot: 2., spacing: 4.2, hub: 2., ring: Some(4.) })
            }
            AppIconSize::Px128 => Drawing::Scaled { rows: 3, fan: 0.66 },
            AppIconSize::Px256 => Drawing::Scaled { rows: 4, fan: 0.66 },
            AppIconSize::Px512 | AppIconSize::Px1024 => Drawing::Scaled { rows: LARGEST_ROWS, fan: LARGEST_FAN },
        }
    }
}

pub(super) enum Drawing {
    /// The fan's own shape, `fan` of the canvas wide.
    Scaled {
        rows: usize,
        fan: f32,
    },
    OnPixels(OnPixels),
}

/// How the biggest sizes draw the fan, which the phone's icon draws too.
const LARGEST_ROWS: usize = 9;
const LARGEST_FAN: f32 = 0.62;

/// macOS's grid for an app icon: the tile is inset by this share of the canvas, and rounded by this share of itself.
/// macOS masks the icon to its own shape anyway, so the tile only has to sit under that mask.
const INSET: f32 = 100. / 1024.;
const CORNER: f32 = 0.225;
/// The tile's edge, as a share of the canvas.
const EDGE: f32 = 0.003;
/// How much a turntable's hub and ring show, against the dots.
const TURNTABLE: f32 = 0.6;
/// Where a working icon has the agent's white light, as a working mark draws it: just right of the middle on the inner
/// row, with the outer row trailing as far behind as a four-row mark's, whatever the rows.
const SWEEP: f32 = 0.66;
const TRAIL: f32 = 0.18;

/// The icon in `style` at `size`, drawn for a Retina display, so it's half as many points wide as its drawing has
/// pixels.
pub fn app_icon(style: AppIconStyle, size: AppIconSize, cx: &App) -> impl IntoElement {
    let colors = colors(cx);
    let width = px(f32::from(size.pixels()) / 2.0);
    canvas(|_, _, _| {}, move |bounds, (), window, _| paint(bounds, style, &size.drawing(), &colors, window))
        .flex_none()
        .w(width)
        .h(width)
}

/// The icon's fan at `size`, as its drawing has it, but alone, with no tile and no light, in black: the item in a
/// Mac's menu bar shows it as a template image, which the menu bar colours as it does its own icons, by how much of
/// each pixel it covers. Drawn for a Retina display, as `app_icon` is.
pub fn template_icon(size: AppIconSize) -> impl IntoElement {
    let colors = Colors::template();
    let width = px(f32::from(size.pixels()) / 2.0);
    canvas(
        |_, _, _| {},
        move |bounds, (), window, _| paint_fan(bounds, AppIconStyle::Idle, &size.drawing(), &colors, window),
    )
    .flex_none()
    .w(width)
    .h(width)
}

/// The iOS app's icon, at the 1024 pixels iOS draws every size from, so 512 points wide. iOS rounds an app's icon to
/// its own shape and wants it opaque, so this is the working icon's tile filling the canvas, with no edge, and the fan
/// as big against it as the 1024 drawing's is against its tile. iOS's corners are about macOS's, so it looks the same.
pub fn phone_icon(cx: &App) -> impl IntoElement {
    let colors = colors(cx);
    canvas(|_, _, _| {}, move |bounds, (), window, _| paint_phone(bounds, &colors, window)).flex_none().size(px(512.))
}

fn colors(cx: &App) -> Colors {
    let app = crate::colors::colors(cx);
    Colors { copper: app.brand, light: app.text, top: app.icon_tile_top, bottom: app.pane, edge: app.edge }
}

/// Copper is the theme's focus ring, as for the brand, the light is the mark's, and the tile fades down to the pane's
/// colour.
struct Colors {
    pub(super) copper: Hsla,
    pub(super) light: Hsla,
    pub(super) top: Hsla,
    pub(super) bottom: Hsla,
    pub(super) edge: Hsla,
}

impl Colors {
    /// A template's, where only how much each pixel covers counts, so the fan is black, and there's no tile to colour.
    fn template() -> Self {
        let none = gpui_kit::transparent_black();
        Colors { copper: gpui_kit::black(), light: gpui_kit::black(), top: none, bottom: none, edge: none }
    }
}

fn paint(bounds: Bounds<Pixels>, style: AppIconStyle, drawing: &Drawing, colors: &Colors, window: &mut Window) {
    let scale = window.scale_factor();
    let side = bounds.size.width;
    let inset = match drawing {
        Drawing::Scaled { .. } => side * INSET,
        Drawing::OnPixels(fan) => px(fan.inset / scale),
    };
    let tile = Bounds::new(
        point(bounds.origin.x + inset, bounds.origin.y + inset),
        size(side - inset * 2.0, side - inset * 2.0),
    );
    let corners = Corners::all(tile.size.width * CORNER);
    let edges = Edges::all(side * EDGE);
    window.paint_quad(quad(tile, corners, tile_fill(colors), edges, colors.edge, BorderStyle::default()));
    paint_fan(bounds, style, drawing, colors, window);
}

/// The fan, on the tile or alone.
fn paint_fan(bounds: Bounds<Pixels>, style: AppIconStyle, drawing: &Drawing, colors: &Colors, window: &mut Window) {
    let side = bounds.size.width;
    match drawing {
        Drawing::Scaled { rows, fan } => scaled(bounds, style, *rows, side * *fan, colors, window),
        Drawing::OnPixels(fan) => on_pixels(bounds, style, fan, colors, window),
    }
}

fn paint_phone(bounds: Bounds<Pixels>, colors: &Colors, window: &mut Window) {
    window.paint_quad(fill(bounds, tile_fill(colors)));
    // The same fan as the Mac's, to the tile rather than the canvas, since the phone's tile fills it.
    let width = bounds.size.width * LARGEST_FAN / (1. - 2. * INSET);
    scaled(bounds, AppIconStyle::Working, LARGEST_ROWS, width, colors, window);
}

fn tile_fill(colors: &Colors) -> Background {
    linear_gradient(180., linear_color_stop(colors.top, 0.), linear_color_stop(colors.bottom, 1.))
}

/// In the middle of the tile, as a fan is in the middle of its box.
#[expect(clippy::disallowed_methods, reason = "the app icon's own drawing, as the mark's")]
fn scaled(
    bounds: Bounds<Pixels>,
    style: AppIconStyle,
    rows: usize,
    width: Pixels,
    colors: &Colors,
    window: &mut Window,
) {
    let fan = Fan::with_rows(Bounds::centered_at(bounds.center(), size(width, width * ASPECT)), rows);
    for dot in fan.dots() {
        fan::disc(window, dot.at, fan.dot, colors.copper);
        let glow = light(style, dot.along, dot.row, rows);
        if glow > 0.01 {
            fan::disc(window, dot.at, fan.dot, colors.light.opacity(glow * LIGHT));
        }
    }
    let turntable = fan.turntable();
    let hub = colors.copper.opacity(TURNTABLE);
    fan::ring(window, fan.center, turntable.radius, turntable.line, hub);
    fan::disc(window, fan.center, turntable.hub, hub);
}

/// Each dot is a square of whole pixels, which at this size is sharper than a circle's soft edge.
#[expect(clippy::disallowed_methods, reason = "the app icon's own drawing, as the mark's")]
fn on_pixels(bounds: Bounds<Pixels>, style: AppIconStyle, fan: &OnPixels, colors: &Colors, window: &mut Window) {
    let scale = window.scale_factor();
    let layout = Layout::of(fan, bounds.size.width * scale / px(1.));
    let at = |(x, y): (f32, f32)| point(bounds.origin.x + px(x / scale), bounds.origin.y + px(y / scale));
    let side = px(fan.dot / scale);
    for dot in &layout.dots {
        let middle = at(dot.at);
        let square = Bounds::new(point(middle.x - side * 0.5, middle.y - side * 0.5), size(side, side));
        window.paint_quad(fill(square, colors.copper));
        let glow = light(style, dot.along, dot.row, fan.rows);
        if glow > 0.01 {
            window.paint_quad(fill(square, colors.light.opacity(glow * LIGHT)));
        }
    }
    let turntable = colors.copper.opacity(TURNTABLE);
    if let Some(ring) = fan.ring {
        fan::ring(window, at(layout.center), px(ring / scale), px(1. / scale), turntable);
    }
    fan::disc(window, at(layout.center), px(fan.hub / 2.0 / scale), turntable);
}

/// How much of the agent's light is on a dot `along` the fan in `row`, of `rows`, in an icon in `style`.
fn light(style: AppIconStyle, along: f32, row: usize, rows: usize) -> f32 {
    match style {
        AppIconStyle::Idle => 0.0,
        AppIconStyle::Working => light_on(along, row, SWEEP, TRAIL / fan::as_f32(rows - 1)),
    }
}

#[cfg(test)]
mod tests {
    use super::{AppIconStyle, SWEEP, TRAIL, light};

    #[test]
    fn the_working_icon_has_the_light_just_right_of_the_middle_with_the_outer_row_trailing() {
        for rows in 2..=9 {
            let outer = rows - 1;

            let at = |along| light(AppIconStyle::Working, along, 0, rows);
            assert!(at(0.5 + 0.1) > at(0.5), "{rows} rows: brighter just right of the middle");
            assert!((light(AppIconStyle::Working, SWEEP, 0, rows) - 1.0).abs() < 1e-6, "{rows} rows: the inner row");
            assert!(
                (light(AppIconStyle::Working, SWEEP - TRAIL, outer, rows) - 1.0).abs() < 1e-6,
                "{rows} rows: outer"
            );
            assert!(light(AppIconStyle::Working, SWEEP, outer, rows) < 1.0, "{rows} rows: the outer row trails");
            assert!(light(AppIconStyle::Working, 0.0, 0, rows) < 0.01, "{rows} rows: the left end is dark");
        }
    }

    #[test]
    fn the_idle_icon_has_no_light() {
        for rows in 2..=9 {
            for along in [0.0, 0.25, 0.5, SWEEP, 1.0] {
                for row in 0..rows {
                    assert!(light(AppIconStyle::Idle, along, row, rows).abs() < f32::EPSILON, "{rows} rows, row {row}");
                }
            }
        }
    }
}
