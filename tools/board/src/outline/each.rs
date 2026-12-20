//! The same part drawn for each value of a list, or for each pairing of two or three lists' values, so a size, a
//! component or a state is seen at each reach, in each combination or in each state from one line of the board. One
//! list is columns, two are columns and rows, and a third draws the grid again for each of its values, under a
//! heading. There's no fourth: with four, the board's author draws the cases worth showing.

use look::{ChipKind, ChipSize, Combination, Input, IssueState, PullRequestState, Reach, Signal, Space, Width, Work};

use super::layout::boxed;
use super::part::{Part, What, here};
use crate::model::{BoxKind, Scope};
use crate::refusal::Place;

/// A value of a list that `each` draws a copy for: one of a dimension's, such as `Reach::Handheld`, a combination,
/// such as `look::Combination::PHONE`, or a component's kind, size or state, such as `IssueState::Done`. One that isn't
/// here yet is added here, as a board first lists it.
pub trait Named: Copy + 'static {
    /// What labels its copies and goes before each ID in them, such as `handheld`.
    fn called(self) -> String;

    /// The reach its copies are drawn at, for a reach or a combination, so each size in them is that reach's.
    fn reach(self) -> Option<Reach> {
        None
    }

    /// The input its copies are drawn for, for an input or a combination, so each component in them responds as it
    /// would.
    fn input(self) -> Option<Input> {
        None
    }

    /// The width its copies are drawn for, for a width, so each layout in them is that width's.
    fn width(self) -> Option<Width> {
        None
    }
}

impl Named for Reach {
    fn called(self) -> String {
        self.name().into()
    }

    fn reach(self) -> Option<Reach> {
        Some(self)
    }
}

impl Named for Input {
    fn called(self) -> String {
        self.name().into()
    }

    fn input(self) -> Option<Input> {
        Some(self)
    }
}

impl Named for Width {
    fn called(self) -> String {
        self.name().into()
    }

    fn width(self) -> Option<Width> {
        Some(self)
    }
}

/// One that isn't real, such as a desk's reach with touch, is called by both its values.
impl Named for Combination {
    fn called(self) -> String {
        self.name().map_or_else(|| format!("{}-{}", self.reach.name(), self.input.name()), Into::into)
    }

    fn reach(self) -> Option<Reach> {
        Some(self.reach)
    }

    fn input(self) -> Option<Input> {
        Some(self.input)
    }
}

/// A kind, a size or a state, called by its variant's name, such as `not-planned` for `IssueState::NotPlanned`.
macro_rules! by_variant {
    ($($state:ty),+) => {
        $(impl Named for $state {
            fn called(self) -> String {
                variant(&format!("{self:?}"))
            }
        })+
    };
}

by_variant!(
    ChipKind,
    ChipSize,
    IssueState,
    PullRequestState,
    Signal,
    look::ButtonKind,
    look::ControlSize,
    look::FieldKind,
    look::RowSize,
    look::SwitchKind,
    look::CardKind,
    look::CardWidth,
    look::DialogWidth
);

/// A state being designed can live in any of the clients. Give its variants the same names in a grid as a kind
/// in `look`, without the board library depending on the design.
#[derive(Clone, Copy)]
pub struct Variant<T>(T);

pub fn variants<T: Copy + std::fmt::Debug + 'static, const N: usize>(states: [T; N]) -> [Variant<T>; N] {
    states.map(Variant)
}

impl<T: Copy + std::fmt::Debug + 'static> Named for Variant<T> {
    fn called(self) -> String {
        variant(&format!("{:?}", self.0))
    }
}

impl<T> Variant<T> {
    pub fn value(self) -> T {
        self.0
    }
}

/// Where a workspace's pull request stands, and `no-pull-request` where it has none.
impl Named for Work {
    fn called(self) -> String {
        match self {
            Work::NoPr => "no-pull-request".into(),
            Work::Draft | Work::Open | Work::Queued | Work::Merged | Work::Closed => variant(&format!("{self:?}")),
        }
    }
}

/// `NotPlanned` as `not-planned`.
fn variant(debug: &str) -> String {
    let mut called = String::new();
    for letter in debug.chars() {
        if letter.is_ascii_uppercase() && !called.is_empty() {
            called.push('-');
        }
        called.push(letter.to_ascii_lowercase());
    }
    called
}

/// A list `each` is given: an array of values, such as `Reach::ALL` or `[Input::Pointer, Input::Touch]`, or all of a
/// state's, such as `IssueState::ALL`.
pub trait List {
    type Value: Named;

    fn values(self) -> Vec<Self::Value>;
}

impl<V: Named, const N: usize> List for [V; N] {
    type Value = V;

    fn values(self) -> Vec<V> {
        self.into()
    }
}

impl<V: Named> List for &[V] {
    type Value = V;

    fn values(self) -> Vec<V> {
        self.to_vec()
    }
}

/// A part drawn for each of `columns`, side by side, each under the value's name: `each(Reach::ALL).draws(controls)`,
/// with `fn controls(_: Reach) -> Part` beside the board's function, which is given the value it's drawn for.
/// `.down(rows)` adds a list of rows, each labelled at its left, and `.again(list)` after it draws that grid again for
/// each of a third list's values, under the value's name.
#[track_caller]
pub fn each<L: List>(columns: L) -> Each<L::Value> {
    Each { at: here(), columns: columns.values() }
}

/// What `each` draws across, before it's told what.
pub struct Each<A> {
    at: Place,
    columns: Vec<A>,
}

/// What `each` draws across and down, before it's told what.
pub struct EachDown<A, B> {
    at: Place,
    columns: Vec<A>,
    rows: Vec<B>,
}

/// The grid `each` draws again for each value of a third list, before it's told what.
pub struct EachAgain<A, B, C> {
    at: Place,
    columns: Vec<A>,
    rows: Vec<B>,
    grids: Vec<C>,
}

impl<A: Named> Each<A> {
    /// A row for each of `rows`.
    #[must_use]
    pub fn down<L: List>(self, rows: L) -> EachDown<A, L::Value> {
        EachDown { at: self.at, columns: self.columns, rows: rows.values() }
    }

    /// What `make` makes for each value, which it's given.
    #[must_use]
    pub fn draws(self, make: fn(A) -> Part) -> Part {
        let copies = self.columns.iter().map(|&column| copy(make(column), vec![marked(column)]));
        drawn(self.at, self.columns.len(), 1, copies.collect())
    }
}

impl<A: Named, B: Named> EachDown<A, B> {
    /// The grid again for each of `grids`.
    #[must_use]
    pub fn again<L: List>(self, grids: L) -> EachAgain<A, B, L::Value> {
        EachAgain { at: self.at, columns: self.columns, rows: self.rows, grids: grids.values() }
    }

    /// What `make` makes for each pairing of a column's value and a row's, which it's given in that order.
    #[must_use]
    pub fn draws(self, make: fn(A, B) -> Part) -> Part {
        let columns = &self.columns;
        let copies = self.rows.iter().flat_map(|&row| {
            columns.iter().map(move |&column| copy(make(column, row), vec![marked(column), marked(row)]))
        });
        drawn(self.at, columns.len(), self.rows.len(), copies.collect())
    }
}

impl<A: Named, B: Named, C: Named> EachAgain<A, B, C> {
    /// What `make` makes for each column's value, row's and grid's, which it's given in that order.
    #[must_use]
    pub fn draws(self, make: fn(A, B, C) -> Part) -> Part {
        let (columns, rows) = (&self.columns, &self.rows);
        let copies = self.grids.iter().flat_map(|&grid| {
            rows.iter().flat_map(move |&row| {
                columns
                    .iter()
                    .map(move |&column| copy(make(column, row, grid), vec![marked(column), marked(row), marked(grid)]))
            })
        });
        drawn(self.at, columns.len(), rows.len(), copies.collect())
    }
}

/// A value's name, and what its copies are drawn for.
fn marked<V: Named>(value: V) -> (String, Vec<Scope>) {
    let scopes = (value.reach().map(Scope::of).into_iter())
        .chain(value.input().map(Scope::of))
        .chain(value.width().map(Scope::of))
        .collect();
    (value.called(), scopes)
}

/// `made`, with its values' names before each ID in it, as `reuse` puts one, so `frame("key", …)` drawn at a desk for
/// touch is `desk.touch.key`, and drawn for each of the values.
fn copy(mut made: Part, values: Vec<(String, Vec<Scope>)>) -> Part {
    let (names, scopes): (Vec<String>, Vec<Vec<Scope>>) = values.into_iter().unzip();
    made.prefixed(&format!("{}.", names.join(".")));
    let scopes = scopes.into_iter().flatten().collect();
    Part { at: made.at, what: What::For { names, scopes, children: vec![made] }, refused: Vec::new() }
}

/// The copies, a grid's after another and in each a row's after another, as `each` lays them out.
fn drawn(at: Place, columns: usize, rows: usize, copies: Vec<Part>) -> Part {
    let count = |many: usize| u16::try_from(many).unwrap_or(u16::MAX);
    let mut drawn = boxed(BoxKind::Each { columns: count(columns), rows: count(rows) });
    drawn.at = at;
    if let What::Box { boxed, children } = &mut drawn.what {
        boxed.layout.gap = Some(Space::XXLarge);
        children.extend(copies);
    }
    drawn
}

#[cfg(test)]
mod tests {
    use look::{ChipKind, ChipSize, Combination, Input, IssueState, Reach, Signal, Width, Work};

    use super::{List as _, Named};

    #[test]
    fn a_copy_is_called_by_its_values_name_and_a_combination_thats_not_real_by_both_of_its_values() {
        let not_real = Combination { reach: Reach::Desk, input: Input::Touch };

        assert_eq!(Reach::ALL.map(Named::called), ["desk", "handheld"]);
        assert_eq!([Input::Pointer, Input::Touch].map(Named::called), ["pointer", "touch"]);
        assert_eq!(Width::ALL.map(Named::called), ["compact", "regular", "wide"]);
        assert_eq!(
            [Combination::COMPUTER, Combination::PHONE, not_real].map(Named::called),
            ["computer", "phone", "desk-touch"]
        );
        let states: Vec<String> = IssueState::ALL.values().into_iter().map(Named::called).collect();
        assert_eq!(states, ["open", "done", "not-planned"]);
        assert_eq!([ChipKind::PullRequest, ChipKind::File].map(Named::called), ["pull-request", "file"]);
        assert_eq!(ChipSize::ALL.values().into_iter().map(Named::called).collect::<Vec<_>>(), ["regular", "small"]);
        assert_eq!([Signal::SettingUp, Signal::Working].map(Named::called), ["setting-up", "working"]);
        assert_eq!([Work::NoPr, Work::Queued].map(Named::called), ["no-pull-request", "queued"]);
    }
}
