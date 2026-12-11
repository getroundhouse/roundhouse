//! The same part drawn for each of a list of values, side by side, each under the value's name, so a size or a
//! component is seen at each reach, or in each combination, from one line of the board.

use look::{Combination, DrawnFor, Input, Reach, Space};

use super::drafts::boxed;
use super::part::{Part, What, here};
use crate::model::{BoxKind, Scope};

/// What [`each`] draws a copy for: one of a dimension's values, such as `Reach::Handheld`, or a combination, such as
/// `look::Combination::PHONE`.
pub trait Named: DrawnFor {
    /// What labels its copy and goes before each ID in it, such as `handheld`.
    fn called(self) -> String;
}

impl Named for Reach {
    fn called(self) -> String {
        self.name().into()
    }
}

impl Named for Input {
    fn called(self) -> String {
        self.name().into()
    }
}

/// One that isn't real, such as a desk's reach with touch, is called by both its values.
impl Named for Combination {
    fn called(self) -> String {
        self.name().map_or_else(|| format!("{}-{}", self.reach.name(), self.input.name()), Into::into)
    }
}

/// What the helper `make` makes, drawn once for each of `values`, side by side, each under the value's name:
/// `each(Reach::ALL, controls)`, with `fn controls() -> Part` beside the board's function. It's made again for each,
/// with the value's name before each ID in it, as `reuse` puts one, so `frame("controls", …)` is `desk.controls` and
/// `handheld.controls`.
#[track_caller]
pub fn each<V: Named>(values: impl IntoIterator<Item = V>, make: fn() -> Part) -> Part {
    let at = here();
    let copies = values.into_iter().map(|value| {
        let name = value.called();
        let mut copy = make();
        copy.prefixed(&format!("{name}."));
        Part { at, what: What::For { name, scope: Scope::of(value), children: vec![copy] }, refused: Vec::new() }
    });
    let mut drawn = boxed(BoxKind::Each);
    if let What::Box { boxed, children } = &mut drawn.what {
        boxed.layout.gap = Some(Space::XXLarge);
        children.extend(copies);
    }
    drawn
}

#[cfg(test)]
mod tests {
    use look::{Combination, Input, Reach};

    use super::Named;

    #[test]
    fn a_copy_is_called_by_its_values_name_and_a_combination_thats_not_real_by_both_of_its_values() {
        let not_real = Combination { reach: Reach::Desk, input: Input::Touch };

        assert_eq!(Reach::ALL.map(Named::called), ["desk", "handheld"]);
        assert_eq!([Input::Pointer, Input::Touch].map(Named::called), ["pointer", "touch"]);
        assert_eq!(
            [Combination::COMPUTER, Combination::PHONE, not_real].map(Named::called),
            ["computer", "phone", "desk-touch"]
        );
    }
}
