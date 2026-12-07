//! The gallery's images a board shows, read before it's laid out, and each cut held to its image once the window says
//! how many pixels it draws to a point.

use std::collections::HashMap;

use gpui_kit::px;

use super::error::RenderError;
use super::laid::points;
use crate::model::{Board, Element, Node, Screen, elements};
use crate::refusal::{Problem, Refusal};
use crate::screens::{Screens, Unread};
use crate::view::{ScreenImage, ScreenImages};

/// Each screen the board shows, with its image's size, which only a checkout that has fetched the image can give.
pub(super) fn images(board: &Board, screens: &Screens) -> Result<ScreenImages, RenderError> {
    let mut images = HashMap::new();
    for screen in shown(board) {
        if images.contains_key(&screen.name) {
            continue;
        }
        let file = screens.file(&screen.name);
        let pixels = screens.pixels(&screen.name).map_err(|unread| match unread {
            Unread::NotFetched => RenderError::NotFetched { file: file.clone() },
            Unread::Unreadable(why) => RenderError::Unreadable { file: file.clone(), why },
        })?;
        images.insert(screen.name.clone(), ScreenImage { file, pixels });
    }
    Ok(ScreenImages(images))
}

/// Refuses each cut that runs past its screen, which is its image's pixels at `scale` to a point.
pub(super) fn cuts_fit(board: &Board, images: &ScreenImages, scale: f32) -> Result<(), RenderError> {
    let refused: Vec<Refusal> = shown(board)
        .filter_map(|screen| {
            let (cut, image) = (screen.cut?, images.0.get(&screen.name)?);
            let (across, down) = crate::view::points(image.pixels, scale);
            let fits =
                f32::from(cut.x) + f32::from(cut.width) <= across && f32::from(cut.y) + f32::from(cut.height) <= down;
            let size = format!("{} by {}", points(px(across)), points(px(down)));
            let problem = Problem::CutPastScreen { name: screen.name.clone(), size };
            (!fits).then_some(Refusal { at: screen.written, problem })
        })
        .collect();
    if refused.is_empty() { Ok(()) } else { Err(RenderError::Refused(refused)) }
}

fn shown(board: &Board) -> impl Iterator<Item = &Screen> {
    elements(board).into_iter().filter_map(|walked| match walked.element {
        Element::Node(Node::Screen(screen)) => Some(screen),
        Element::Section(_)
        | Element::Question(_)
        | Element::Choice(_)
        | Element::Note(_)
        | Element::Rail(_)
        | Element::Arranged(_)
        | Element::Node(_) => None,
    })
}
