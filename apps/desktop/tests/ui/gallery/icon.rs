//! The app icon, in each style and at every size macOS keeps a drawing for, checked against its images in the
//! style's iconset in `apps/desktop/icons/`. `iconutil` packs the app's, `working.iconset`, into the `.icns` the app
//! is packaged with, and `tools/package/ico.py` packs five of its drawings into `AppIcon.ico` beside it, for Windows,
//! which `tools/package/test_ico.py` fails on once the drawings change, until it's made again. The iOS app's icon is
//! drawn and checked here too, against its asset catalog's, and so is the item's in the menu bar, against its images
//! in `apps/desktop/icons/menu-bar/`, which the app has the item show.

#![cfg(test)]

use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::{
    Context, HeadlessAppContext, Hsla, IntoElement, ParentElement as _, Pixels, PlatformTextSystem, Render, Size,
    Styled as _, Window, black, div, px, size, white,
};
use image::{Rgba, RgbaImage};
use look::{AppIconSize, AppIconStyle};
use spec_screens::{UPDATE, Verdict, accept_file, compare_file};

use super::headless;

/// The iconset's files, and the drawing each holds. macOS names them by points and scale, so some share a drawing.
const FILES: [(&str, AppIconSize); 10] = [
    ("icon_16x16.png", AppIconSize::Px16),
    ("icon_16x16@2x.png", AppIconSize::Px32),
    ("icon_32x32.png", AppIconSize::Px32),
    ("icon_32x32@2x.png", AppIconSize::Px64),
    ("icon_128x128.png", AppIconSize::Px128),
    ("icon_128x128@2x.png", AppIconSize::Px256),
    ("icon_256x256.png", AppIconSize::Px256),
    ("icon_256x256@2x.png", AppIconSize::Px512),
    ("icon_512x512.png", AppIconSize::Px512),
    ("icon_512x512@2x.png", AppIconSize::Px1024),
];
/// The one file beside the iconsets, which isn't drawn here: the Windows icon, which `tools/package/ico.py` makes from
/// `working.iconset`, and `tools/package/test_ico.py` checks is what it makes from the drawings now.
const WINDOWS_ICON: &str = "AppIcon.ico";
/// The folder beside the iconsets that holds the item's icon in the menu bar, the sidebar's mark in one ink as a
/// template, with its files, named by points and scale as an iconset's are, and the display's pixels to a point each
/// is drawn for. The app has them as `menu_bar::system`'s `ICON`.
const MENU_BAR: &str = "menu-bar";
const MENU_BAR_FILES: [(&str, f32); 2] = [("icon_26x16.png", 1.), ("icon_26x16@2x.png", 2.)];

#[test]
fn every_size_of_the_icon_looks_as_approved() {
    let update = std::env::var_os(UPDATE).is_some();
    let out = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../.context/gallery");
    std::fs::create_dir_all(&out).unwrap();
    let text_system: Arc<dyn PlatformTextSystem> = Arc::new(gpui_apple::AppleTextSystem::new());
    let mut cx = headless::app(&text_system);
    let mut problems = Vec::new();
    for style in AppIconStyle::ALL {
        for size in AppIconSize::ALL {
            let drawn = draw(&mut cx, Drawn::App(style, size), None);
            let pixels = u32::from(size.pixels());
            assert_eq!(drawn.dimensions(), (pixels, pixels), "drawn at 2x, so each point is two pixels");
            drawn.save(out.join(format!("icon-{}-{pixels}.png", name(style)))).unwrap();
            let files: Vec<&str> = FILES.iter().filter(|(_, s)| *s == size).map(|(file, _)| *file).collect();
            if files.is_empty() {
                problems.push(format!("the {pixels}px icon has no file"));
            }
            for file in files {
                let path = iconset(style).join(file);
                let which = format!("{}.iconset/{file}", name(style));
                if update {
                    accept_file(&path, &drawn);
                    continue;
                }
                match compare_file(&path, &drawn) {
                    Verdict::Matches => {}
                    Verdict::Differs => problems.push(format!("{which} no longer matches the {pixels}px icon")),
                    Verdict::Missing => problems.push(format!("{which} is missing")),
                }
            }
        }
    }
    problems.extend(unknown_files().into_iter().map(|path| format!("{path} isn't one of the icon's files")));
    assert!(
        problems.is_empty(),
        "{}\n\nWhat each size looks like now is in .context/gallery/. If a change is meant, {UPDATE}=1 accepts it.",
        problems.join("\n")
    );
}

/// The item's in the menu bar: the sidebar's mark in black, so only how much of each pixel it covers counts, as a
/// template's, drawn for a display with one pixel to a point and for one with two.
#[test]
fn the_menu_bar_icon_looks_as_approved() {
    let update = std::env::var_os(UPDATE).is_some();
    let out = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../.context/gallery");
    std::fs::create_dir_all(&out).unwrap();
    let text_system: Arc<dyn PlatformTextSystem> = Arc::new(gpui_apple::AppleTextSystem::new());
    let mut cx = headless::app(&text_system);
    let mut problems = Vec::new();
    for (file, scale) in MENU_BAR_FILES {
        let drawn = draw(&mut cx, Drawn::Template, Some(scale));
        let points = look::template_mark_size();
        let pixels = (device_pixels(points.width / px(1.) * scale), device_pixels(points.height / px(1.) * scale));
        assert_eq!(drawn.dimensions(), pixels, "{file} is the item's size at {scale} pixels to a point");
        assert!(drawn.pixels().all(|pixel| pixel.0[..3] == [0, 0, 0]), "the {file} template has a colour");
        drawn.save(out.join(format!("icon-menu-bar-{}.png", pixels.0))).unwrap();
        let path = icons().join(MENU_BAR).join(file);
        if update {
            accept_file(&path, &drawn);
            continue;
        }
        match compare_file(&path, &drawn) {
            Verdict::Matches => {}
            Verdict::Differs => problems.push(format!("{MENU_BAR}/{file} no longer matches the menu bar's icon")),
            Verdict::Missing => problems.push(format!("{MENU_BAR}/{file} is missing")),
        }
    }
    assert!(
        problems.is_empty(),
        "{}\n\nWhat it looks like now is in .context/gallery/. If a change is meant, {UPDATE}=1 accepts it.",
        problems.join("\n")
    );
}

/// The iOS app's, which is opaque, and kept without an alpha channel, since App Store Connect refuses an icon with one.
#[test]
fn the_phone_icon_looks_as_approved() {
    let text_system: Arc<dyn PlatformTextSystem> = Arc::new(gpui_apple::AppleTextSystem::new());
    let mut cx = headless::app(&text_system);
    let picture = headless::draw(&mut cx, size(px(512.), px(512.)), |_| PhoneIcon);
    assert!(picture.settled, "the phone's icon keeps changing");
    let drawn = picture.image;
    assert_eq!(drawn.dimensions(), (1024, 1024), "drawn at 2x, so each point is two pixels");
    assert!(drawn.pixels().all(|pixel| pixel.0[3] == 255), "opaque");
    let out = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../.context/gallery");
    std::fs::create_dir_all(&out).unwrap();
    drawn.save(out.join("icon-phone-1024.png")).unwrap();
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../mobile-ios/ios/Assets.xcassets/AppIcon.appiconset/icon-1024.png");
    if std::env::var_os(UPDATE).is_some() {
        image::DynamicImage::ImageRgba8(drawn).to_rgb8().save(&path).unwrap();
        return;
    }
    let kept = image::open(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    assert!(!kept.color().has_alpha(), "{} has an alpha channel", path.display());
    assert!(
        matches!(compare_file(&path, &drawn), Verdict::Matches),
        "{} no longer matches the phone's icon. What it looks like now is in .context/gallery/. If a change is meant, \
         {UPDATE}=1 accepts it.",
        path.display()
    );
}

struct PhoneIcon;

impl Render for PhoneIcon {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(look::phone_icon(cx))
    }
}

/// Which icon is drawn: the app's, in a style and at a size, or the menu bar's template.
#[derive(Clone, Copy)]
enum Drawn {
    App(AppIconStyle, AppIconSize),
    Template,
}

impl Drawn {
    /// How big it is, in points.
    fn points(self) -> Size<Pixels> {
        match self {
            Drawn::App(_, icon) => {
                let side = px(f32::from(icon.pixels()) / 2.0);
                size(side, side)
            }
            Drawn::Template => look::template_mark_size(),
        }
    }
}

/// The icon over a backdrop of one colour.
struct Icon {
    drawn: Drawn,
    backdrop: Hsla,
}

impl Render for Icon {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let icon = match self.drawn {
            Drawn::App(style, size) => look::app_icon(style, size, cx).into_any_element(),
            Drawn::Template => look::template_mark().into_any_element(),
        };
        div().size_full().bg(self.backdrop).child(icon)
    }
}

/// Clear around what it draws, at `scale` pixels to a point, or at the app's. The renderer only draws opaque pictures,
/// so it's drawn over black and over white, and the two give back how much of each pixel the icon covers, and in what
/// colour.
fn draw(cx: &mut HeadlessAppContext, drawn: Drawn, scale: Option<f32>) -> RgbaImage {
    unblend(&over(cx, drawn, scale, black()), &over(cx, drawn, scale, white()))
}

/// In a window exactly as big as the icon.
fn over(cx: &mut HeadlessAppContext, drawn: Drawn, scale: Option<f32>, backdrop: Hsla) -> RgbaImage {
    let points = drawn.points();
    let picture = headless::draw_at(cx, points, scale, move |_| Icon { drawn, backdrop });
    let which = match drawn {
        Drawn::App(style, _) => name(style),
        Drawn::Template => MENU_BAR,
    };
    assert!(picture.settled, "the {which} icon, {points:?}, keeps changing");
    // Drawn at a smaller scale than the app's, it's in the picture's top left corner.
    let Some(scale) = scale else { return picture.image };
    let pixels = |points: Pixels| device_pixels(points / px(1.) * scale);
    image::imageops::crop_imm(&picture.image, 0, 0, pixels(points.width), pixels(points.height)).to_image()
}

#[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "an icon's side, a few dozen pixels")]
fn device_pixels(pixels: f32) -> u32 {
    pixels.round() as u32
}

/// A pixel the icon covers by `a` comes out as `a × colour` over black, and `a × colour + 1 − a` over white. So the
/// difference between them gives `a`, and the pixel over black then gives the colour.
fn unblend(on_black: &RgbaImage, on_white: &RgbaImage) -> RgbaImage {
    RgbaImage::from_fn(on_black.width(), on_black.height(), |x, y| {
        let (dark, light) = (on_black.get_pixel(x, y).0, on_white.get_pixel(x, y).0);
        let gap = (0..3).map(|i| f32::from(light[i]) - f32::from(dark[i])).sum::<f32>() / 3.0;
        let alpha = (255.0 - gap).clamp(0.0, 255.0);
        if alpha < 0.5 {
            return Rgba([0, 0, 0, 0]);
        }
        let channel = |i: usize| byte(f32::from(dark[i]) * 255.0 / alpha);
        Rgba([channel(0), channel(1), channel(2), byte(alpha)])
    })
}

#[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "clamped to a byte's range first")]
fn byte(value: f32) -> u8 {
    value.round().clamp(0.0, 255.0) as u8
}

/// What a style's iconset is called.
fn name(style: AppIconStyle) -> &'static str {
    match style {
        AppIconStyle::Idle => "idle",
        AppIconStyle::Working => "working",
    }
}

fn icons() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("icons")
}

fn iconset(style: AppIconStyle) -> PathBuf {
    icons().join(format!("{}.iconset", name(style)))
}

/// Files in `icons/` that nothing checks: an iconset for no style, a file in a style's iconset for no size, a file in
/// the menu bar's folder that isn't one of its own, or any other file beside the iconsets but the Windows icon.
fn unknown_files() -> Vec<String> {
    let names = |dir: PathBuf| -> Vec<String> {
        let entries = std::fs::read_dir(dir).into_iter().flatten().map(|entry| entry.unwrap().file_name());
        entries.map(|name| name.to_string_lossy().into_owned()).collect()
    };
    let styles: Vec<String> = AppIconStyle::ALL.iter().map(|style| format!("{}.iconset", name(*style))).collect();
    let known = |file: &String| styles.contains(file) || file == WINDOWS_ICON || file == MENU_BAR;
    let mut unknown: Vec<String> = names(icons()).into_iter().filter(|file| !known(file)).collect();
    for style in AppIconStyle::ALL {
        let files = names(iconset(style)).into_iter().filter(|file| !FILES.iter().any(|(known, _)| known == file));
        unknown.extend(files.map(|file| format!("{}.iconset/{file}", name(style))));
    }
    let files =
        names(icons().join(MENU_BAR)).into_iter().filter(|file| !MENU_BAR_FILES.iter().any(|(known, _)| known == file));
    unknown.extend(files.map(|file| format!("{MENU_BAR}/{file}")));
    unknown
}
