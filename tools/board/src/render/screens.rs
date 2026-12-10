//! The gallery's images a board shows, read before it's laid out, and each cut and ring held to its image once the
//! window says how many pixels it draws to a point.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::time::Duration;

use gpui_kit::px;

use super::error::RenderError;
use super::laid::points;
use crate::id::Id;
use crate::model::{Address, Board, Element, Node, Screen, elements};
use crate::refusal::{Problem, Refusal};
use crate::screens::{Screens, Unread};
use crate::view::{ScreenImage, ScreenImages, shown as shown_of};

/// Each picture the board shows, with its image's size, which only a checkout that has fetched the image, or had the
/// gallery draw it, can give. Every picture the gallery hasn't drawn is said at once, with what draws it. When only
/// the element at `alone` is drawn, only its pictures are read, so a part with none is drawn where the gallery has
/// drawn nothing.
pub(super) fn images(board: &Board, screens: &Screens, alone: Option<&Address>) -> Result<ScreenImages, RenderError> {
    let mut images = HashMap::new();
    let mut not_drawn: BTreeMap<Option<&Id>, BTreeSet<&str>> = BTreeMap::new();
    for screen in shown_in(board, alone) {
        let key = (screen.name.clone(), screen.drawn.clone());
        if images.contains_key(&key) {
            continue;
        }
        let file = screens.file(&screen.name, &screen.drawn);
        match screens.pixels(&screen.name, &screen.drawn) {
            Ok(pixels) => {
                images.insert(key, ScreenImage { file, pixels });
            }
            Err(Unread::NotDrawn) => {
                not_drawn.entry(screen.drawn.built.as_ref()).or_default().insert(&screen.name);
            }
            Err(Unread::NotFetched) => return Err(RenderError::NotFetched { file }),
            Err(Unread::Unreadable(why)) => return Err(RenderError::Unreadable { file, why }),
        }
    }
    if not_drawn.is_empty() {
        return Ok(ScreenImages(images));
    }
    let commands = not_drawn.into_iter().map(|(built, names)| draws(built, &names)).collect();
    Err(RenderError::NotDrawn { commands })
}

/// The command that has the gallery draw these screens, each in its window and as it crops it, from the checkout as
/// it is. For a build, it's run with the build's change made, and names the build.
fn draws(built: Option<&Id>, names: &BTreeSet<&str>) -> String {
    let names: Vec<&str> = names.iter().copied().collect();
    let built = built.map_or_else(String::new, |built| format!("ROUNDHOUSE_BUILT={built} "));
    format!(
        "{built}ROUNDHOUSE_WINDOWS={} cargo test -p desktop --test ui gallery::windows -- --ignored",
        names.join(",")
    )
}

/// How long ago the gallery drew each picture the board shows that it draws when asked, oldest first, since such a
/// picture is the checkout as it was then.
pub(super) fn ages(board: &Board, screens: &Screens) -> Vec<(String, Duration)> {
    let mut seen = BTreeSet::new();
    let mut ages: Vec<(String, Duration)> = shown(board)
        .filter(|screen| seen.insert((&screen.name, screen.drawn.window, &screen.drawn.built)))
        .filter_map(|screen| {
            let age = screens.age(&screen.name, &screen.drawn)?;
            let window = if screen.drawn.window { "'s window" } else { "" };
            let built = screen.drawn.built.as_ref().map_or_else(String::new, |built| format!(", built as {built}"));
            Some((format!("{}{window}{built}", screen.name), age))
        })
        .collect();
    ages.sort_by_key(|(_, age)| std::cmp::Reverse(*age));
    ages
}

/// Refuses each cut that runs past its screen, which is its image's pixels at `scale` to a point, and each ring that
/// runs past what's shown of it.
pub(super) fn cuts_fit(board: &Board, images: &ScreenImages, scale: f32) -> Result<(), RenderError> {
    let mut refused = Vec::new();
    for screen in shown(board) {
        let Some(image) = images.of(screen) else { continue };
        let whole = crate::view::points(image.pixels, scale);
        let fits = |within: (f32, f32), x: u16, y: u16, width: u16, height: u16| {
            f32::from(x) + f32::from(width) <= within.0 && f32::from(y) + f32::from(height) <= within.1
        };
        let size = |of: (f32, f32)| format!("{} by {}", points(px(of.0)), points(px(of.1)));
        if screen.cut.is_some_and(|cut| !fits(whole, cut.x, cut.y, cut.width, cut.height)) {
            let problem = Problem::CutPastScreen { name: screen.name.clone(), size: size(whole) };
            refused.push(Refusal { at: screen.written, problem });
            continue;
        }
        let within = shown_of(screen.cut, whole);
        if screen.rings.iter().any(|ring| !fits(within, ring.x, ring.y, ring.width, ring.height)) {
            let problem = Problem::RingPastScreen { name: screen.name.clone(), size: size(within) };
            refused.push(Refusal { at: screen.written, problem });
        }
    }
    if refused.is_empty() { Ok(()) } else { Err(RenderError::Refused(refused)) }
}

fn shown(board: &Board) -> impl Iterator<Item = &Screen> {
    shown_in(board, None)
}

/// The screens the element at `within` holds, or the whole board's.
fn shown_in<'a>(board: &'a Board, within: Option<&Address>) -> impl Iterator<Item = &'a Screen> {
    let inside =
        elements(board).into_iter().filter(move |walked| within.is_none_or(|held| held.holds(&walked.address)));
    inside.filter_map(|walked| match walked.element {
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

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::draws;

    #[test]
    fn what_draws_a_screen_names_each_screen_and_the_build_its_from() {
        let names = BTreeSet::from(["retrying", "request-failed"]);
        let red = "red".parse().unwrap();

        assert_eq!(
            draws(None, &names),
            "ROUNDHOUSE_WINDOWS=request-failed,retrying cargo test -p desktop --test ui gallery::windows -- --ignored"
        );
        assert!(
            draws(Some(&red), &names).starts_with("ROUNDHOUSE_BUILT=red ROUNDHOUSE_WINDOWS=request-failed,retrying ")
        );
    }
}
