//! A real component on a board: `look`'s own builder, made one of the board's parts. Whatever isn't one is a draft.

use std::any::Any;

use gpui_kit::{IntoElement, ParentElement};

use super::part::{Part, What, id_of};
use crate::model::{Component, Draw};
use crate::refusal::Problem;

/// A real component, with its ID, which a note is pinned to: `frame("retry", look::button("retry", …))`. It's
/// anything `look` builds, drawn as the app draws it.
#[track_caller]
pub fn frame<C: IntoElement + 'static>(id: &str, component: C) -> Part {
    let fault = fault(&component);
    framed::<C>(id, "frame", false, fault, Draw::new(move |_| component.into_any_element()))
}

/// A real component that holds what the board gives it in `.of([…])`, such as a list row's words:
/// `holder("row", look::list_row("row", RowSize::Regular)).of([text("Retry a failed setup")])`.
#[track_caller]
pub fn holder<C: IntoElement + ParentElement + 'static>(id: &str, component: C) -> Part {
    let fault = fault(&component);
    framed::<C>(id, "holder", true, fault, Draw::new(move |held| component.children(held).into_any_element()))
}

#[track_caller]
fn framed<C>(id: &str, written: &'static str, holds: bool, fault: Option<Problem>, draw: Draw) -> Part {
    let mut refused = Vec::new();
    let id = id_of(id, written, &mut refused);
    let component = id.map(|id| Component { id, name: named::<C>(), children: Vec::new(), draw, handheld: false });
    let mut part = Part { refused, ..Part::new(What::Frame { component, holds, children: Vec::new() }) };
    if let Some(fault) = fault {
        part.refuse(fault);
    }
    part
}

/// What `look` would stop on as it draws the component, which only a chip says of itself.
fn fault<C: 'static>(component: &C) -> Option<Problem> {
    let chip = (component as &dyn Any).downcast_ref::<look::Chip>()?;
    Some(Problem::CantDraw { component: named::<look::Chip>(), why: chip.fault()? })
}

/// The type's own name, such as `Chip` for `look::chips::chip::Chip`.
fn named<C>() -> &'static str {
    let path = std::any::type_name::<C>();
    let path = path.split('<').next().unwrap_or(path);
    path.rsplit("::").next().unwrap_or(path)
}

#[cfg(test)]
mod tests {
    use look::{ChipKind, ChipSize, PullRequestState, RowSize};

    use super::*;
    use crate::outline::text;

    #[test]
    fn a_component_is_called_by_its_types_name() {
        assert_eq!(named::<look::Chip>(), "Chip");
        assert_eq!(named::<Vec<look::Chip>>(), "Vec");
    }

    #[test]
    fn a_chip_given_what_it_cant_be_drawn_with_is_refused() {
        let fine = frame("fine", look::chip(ChipKind::File, ChipSize::Regular, "src/model.rs").lines(12, None));
        let small = frame("small", look::chip(ChipKind::File, ChipSize::Small, "src/model.rs").lines(12, None));
        let another = frame("pr", look::chip(ChipKind::Issue, ChipSize::Regular, "#1").state(PullRequestState::Open));

        assert_eq!(fine.refused, []);
        assert!(matches!(small.refused[0].problem, Problem::CantDraw { component: "Chip", .. }));
        assert!(matches!(another.refused[0].problem, Problem::CantDraw { component: "Chip", .. }));
    }

    #[test]
    fn only_a_holder_holds_what_the_board_gives_it() {
        let row = holder("row", look::list_row("row", RowSize::Regular)).of([text("Hi")]);
        let chip = frame("chip", look::chip(ChipKind::Site, ChipSize::Regular, "docs.rs")).of([text("Hi")]);

        assert_eq!(row.refused, []);
        assert!(matches!(chip.refused[0].problem, Problem::NotFor { method: "of", part: "frame", .. }));
    }
}
