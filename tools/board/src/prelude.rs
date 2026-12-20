//! Everything a board names, so its file starts `use board::prelude::*;` and names nothing else: the board's parts,
//! `look`, `client_ui` and `client_transcript` for their components, and the tokens each part takes.

// And `client_transcript` for the transcript's, such as `client_transcript::call_line(…)`.
pub use client_transcript;
pub use client_ui;
// So a component that holds others, such as a list row, is given words or a component with `.child(…)`.
pub use gpui_kit::ParentElement as _;
pub use gpui_kit::assets::IconName as Lucide;
// A board names `look` for its components, such as `look::chip(…)`.
pub use look;
pub use look::{
    BadgeKind, BannerKind, ButtonKind, CardKind, CardWidth, ChipKind, ChipSize, Color, Combination, ControlSize,
    Corner, CountKind, DialogWidth, FieldKind, IconSize, Input, IssueState, KeyKind, PillKind, PullRequestState, Reach,
    RowSize, Signal, Size, Space, Strength, SwitchKind, Type, Width, Work,
};

// A board names `values` for a foundation's values drawn from `look`, such as `values::greys()`.
pub use crate::model::{Align, Arrange, Canvas, Flex, Justify, Length, Sides, Status};
pub use crate::outline::{
    Board, Part, Shape, Variant, across, board, cost, decided, each, explained, frame, grid, holder, icon, mark,
    mark_sizes, note, option, panel, part, question, rail, recommend, reuse, says, scene, section, shape, stack, text,
    variants, words,
};
pub use crate::values;
