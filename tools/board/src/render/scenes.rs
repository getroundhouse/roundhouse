//! Each scene is drawn once before layout, so every pass sees the same pixels.

use std::collections::BTreeMap;

use gpui_kit::px;

use super::error::RenderError;
use super::laid::points;
use crate::model::{Address, Board, Element, Node, Scene, elements};
use crate::refusal::{Problem, Refusal};
use crate::view::{SceneImages, shown as shown_of};

#[derive(Default)]
struct Views {
    frame: bool,
    window: bool,
}

/// Only run the scenes inside the requested element.
pub(super) fn images(board: &Board, alone: Option<&Address>) -> Result<SceneImages, RenderError> {
    let mut scenes = BTreeMap::<&str, Views>::new();
    for scene in shown_in(board, alone) {
        let views = scenes.entry(&scene.name).or_default();
        if scene.window {
            views.window = true;
        } else {
            views.frame = true;
        }
    }
    let mut images = SceneImages::default();
    if !scenes.is_empty() {
        draw_scenes(scenes, &mut images)?;
    }
    Ok(images)
}

/// Capture each state once, even when a board shows both its window and several crops of it.
#[cfg(target_os = "macos")]
fn draw_scenes(wanted: BTreeMap<&str, Views>, images: &mut SceneImages) -> Result<(), RenderError> {
    use std::cell::LazyCell;

    use desktop_scenes::SceneWindow;

    use crate::view::SceneImage;

    let picture = |image: image::RgbaImage| {
        let pixels = image.dimensions();
        SceneImage { source: image_view::from_rgba(image).into(), pixels }
    };
    let text = super::text_system::text_system()?;
    for (name, views) in wanted {
        let failed = |why| RenderError::Scene { name: name.to_owned(), why };
        let scene = crate::catalog::find(name).ok_or_else(|| failed("unknown scene".into()))?;
        let capture = scene.draw(&text);
        if !capture.problems.is_empty() {
            return Err(failed(capture.problems.join("\n")));
        }
        if !capture.picture.settled {
            return Err(failed("the picture keeps changing".into()));
        }
        // Convert the frame once if either view needs it. Cloning a SceneImage shares its pixels.
        let frame = LazyCell::new(|| picture(capture.picture.image));
        if views.frame {
            images.0.insert((name.to_owned(), false), frame.clone());
        }
        if views.window {
            let window = match capture.window {
                SceneWindow::Unavailable => return Err(failed("this scene has no desktop window".into())),
                SceneWindow::SameAsPicture => frame.clone(),
                SceneWindow::CroppedFrom(window) => picture(window),
            };
            images.0.insert((name.to_owned(), true), window);
        }
    }
    Ok(())
}

#[cfg(not(target_os = "macos"))]
fn draw_scenes(_: BTreeMap<&str, Views>, _: &mut SceneImages) -> Result<(), RenderError> {
    Err(RenderError::NotAMac)
}

/// Refuses each cut that runs past its scene, which is its image's pixels at `scale` to a point, and each ring that
/// runs past what's shown of it.
pub(super) fn cuts_fit(board: &Board, images: &SceneImages, scale: f32) -> Result<(), RenderError> {
    let mut refused = Vec::new();
    for scene in shown(board) {
        let Some(image) = images.of(scene) else { continue };
        let whole = crate::view::points(image.pixels, scale);
        let fits = |within: (f32, f32), x: u16, y: u16, width: u16, height: u16| {
            f32::from(x) + f32::from(width) <= within.0 && f32::from(y) + f32::from(height) <= within.1
        };
        let size = |of: (f32, f32)| format!("{} by {}", points(px(of.0)), points(px(of.1)));
        if scene.cut.is_some_and(|cut| !fits(whole, cut.x, cut.y, cut.width, cut.height)) {
            let problem = Problem::CutPastScene { name: scene.name.clone(), size: size(whole) };
            refused.push(Refusal { at: scene.written, problem });
            continue;
        }
        let within = shown_of(scene.cut, whole);
        if scene.rings.iter().any(|ring| !fits(within, ring.x, ring.y, ring.width, ring.height)) {
            let problem = Problem::RingPastScene { name: scene.name.clone(), size: size(within) };
            refused.push(Refusal { at: scene.written, problem });
        }
    }
    if refused.is_empty() { Ok(()) } else { Err(RenderError::Refused(refused)) }
}

fn shown(board: &Board) -> impl Iterator<Item = &Scene> {
    shown_in(board, None)
}

/// The scenes the element at `within` holds, or the whole board's.
fn shown_in<'a>(board: &'a Board, within: Option<&Address>) -> impl Iterator<Item = &'a Scene> {
    let inside =
        elements(board).into_iter().filter(move |walked| within.is_none_or(|held| held.holds(&walked.address)));
    inside.filter_map(|walked| match walked.element {
        Element::Node(Node::Scene(scene)) => Some(scene),
        Element::Section(_)
        | Element::Question(_)
        | Element::Choice(_)
        | Element::Note(_)
        | Element::Rail(_)
        | Element::Arranged(_)
        | Element::Node(_) => None,
    })
}

#[cfg(all(test, target_os = "macos"))]
#[test]
fn a_frame_showing_the_whole_window_shares_its_pixels_with_the_window() {
    use std::sync::Arc;

    use gpui_kit::ImageSource;

    let name = "changes-hidden";
    let wanted = BTreeMap::from([(name, Views { frame: true, window: true })]);
    let mut images = SceneImages::default();

    draw_scenes(wanted, &mut images).unwrap();

    let source = |window| &images.0[&(name.to_owned(), window)].source;
    let (ImageSource::Render(frame), ImageSource::Render(window)) = (source(false), source(true)) else {
        panic!("both views should use the rendered scene");
    };
    assert!(Arc::ptr_eq(frame, window));
}
