//! Everything a board names, so its file starts `use board::prelude::*;` and names nothing else: the board's parts,
//! `look` for its components, and the tokens each part takes.

pub use design::Status;
pub use gpui_kit::assets::IconName as Lucide;
pub use look::{
    BadgeKind, BannerKind, ButtonKind, CardKind, CardWidth, ChipKind, ChipSize, Color, ControlSize, Corner, CountKind,
    DialogWidth, IconSize, IssueState, KeyKind, PillKind, PullRequestState, RowSize, Signal, Size, Space, Strength,
    Type, Work,
};
// A board names `look` for its components, such as `look::chip(…)`.
pub use look;

pub use crate::model::{Align, Arrange, Flex, Justify, Length, Sides};
pub use crate::outline::{
    Board, Part, Shape, across, board, cost, decided, frame, grid, holder, icon, mark, note, option, panel, part,
    picture, question, rail, recommend, reuse, says, section, shape, stack, text, words,
};
