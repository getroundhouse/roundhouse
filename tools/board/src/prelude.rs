//! Everything a board names, so its file starts `use board::prelude::*;` and names nothing else: the board's parts,
//! `look` for its components, and the tokens each part takes.

pub use gpui_kit::assets::IconName as Lucide;
// A board names `look` for its components, such as `look::chip(…)`.
pub use look;
pub use look::{
    BadgeKind, BannerKind, ButtonKind, CardKind, CardWidth, ChipKind, ChipSize, Color, ControlSize, Corner, CountKind,
    DialogWidth, IconSize, IssueState, KeyKind, PillKind, PullRequestState, RowSize, Signal, Size, Space, Strength,
    Type, Work,
};

// A board names `values` for a foundation's values drawn from `look`, such as `values::greys()`.
pub use crate::model::{Align, Arrange, Flex, Justify, Length, Sides, Status};
pub use crate::outline::{
    Board, Part, Shape, across, board, cost, decided, frame, grid, holder, icon, mark, note, option, panel, part,
    question, rail, recommend, reuse, says, screen, section, shape, stack, text, words,
};
pub use crate::values;
