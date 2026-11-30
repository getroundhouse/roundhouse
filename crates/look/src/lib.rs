//! How the app looks, everywhere it's drawn: every colour it draws with, every kind of text it sets and every corner it
//! rounds, by what each is for, every step of space, every size a button, a bar, a row and an icon come in, the width
//! of an edge, the theme over the kit's made from them, code's colours, the words that changed within a diff's lines,
//! text of different sizes on one baseline, the status mark, the ring for a background task and the robot for a
//! subagent at work there, how an image is fitted to the room there is, the app icon, plan mode's texture, which is
//! made from the mark, the pointing hand, the button that copies, the parts of the window tests find by where they're
//! drawn, how long things take to move, a hover card that waits like a tooltip, a chat's cache, and the time text on
//! screen reads, which pictures hold still with everything that moves.
//! `docs/spec/look.md` has the rules these follow, and `docs/spec/components.md` the status mark's and the app icon's.
//! It's its own crate because the apps and `transcript` both draw with it, and `transcript` can't depend on an app.

#![warn(clippy::wildcard_enum_match_arm)]

mod app_icon;
mod assets;
mod badges;
mod banners;
mod bars;
mod baseline;
mod cache;
mod cards;
mod chips;
mod clock;
mod colors;
mod control_sizes;
mod controls;
mod copy;
mod counts;
#[cfg(test)]
mod design_tokens;
mod dialogs;
mod empty_states;
mod fan;
mod fields;
mod file_icons;
mod fit;
mod hand;
mod heights;
mod highlight;
mod hover;
mod icon_sizes;
mod keys;
mod lines;
mod list_rows;
mod mark;
mod menus;
pub mod motion;
mod moving;
mod named;
mod pills;
mod plan;
mod raised;
mod region;
mod robot;
mod shape;
mod sheets;
mod small_fan;
mod space;
#[cfg(test)]
mod spec_table;
mod switches;
mod tabs;
mod task_ring;
mod theme;
mod toggles;
mod tooltips;
mod top_bars;
mod traits;
mod typography;
mod videos;
mod whole_pixels;
mod word_changes;
mod work;

pub use app_icon::{AppIconSize, AppIconStyle, app_icon, phone_icon};
pub use assets::Assets;
pub use badges::{Badge, BadgeKind, Label, badge, label};
pub use banners::{Banner, BannerKind, banner};
pub use bars::{Bar, BarKind, bar};
pub use baseline::{LineText, Placed};
pub use cache::{CacheMark, cache_mark, expires_in, minutes_left, next_minute_in_ms};
pub use cards::{Card, CardHeading, CardKind, CardWidth, card, card_heading};
pub use chips::{Chip, ChipKind, ChipSize, GithubState, IssueState, PullRequestState, chip};
#[cfg(any(test, feature = "testing"))]
pub use clock::hold_still;
pub use clock::{
    ago, changes_in_ms, date, date_and_time, day_ago, day_and_time, days_apart, local_time, months_apart,
    next_day_at_ms, now_ms, time_of_day,
};
#[cfg(any(test, feature = "testing"))]
pub use colors::NamedColor;
pub use colors::{Colors, Strength, colors};
pub use control_sizes::ControlSize;
pub use controls::{Button, ButtonKind, MenuButton, Side, Sizing, button, glyph_button, icon_button, stop_button};
pub use copy::{copy_button, copy_button_shown_while_over};
pub use counts::{Count, CountKind, LinesChanged, LinesKind, count, lines_changed};
#[cfg(any(test, feature = "testing"))]
pub use dialogs::shown_dialog;
pub use dialogs::{
    Dialog, DialogWidth, PlainDialog, close_dialog, close_every_dialog, dialog, dialog_open, open_dialog,
    open_plain_dialog, plain_dialog,
};
pub use empty_states::{Empty, EmptyKind, NothingToShow, empty, nothing_to_show};
pub use fields::{Field, FieldKind, field};
pub use file_icons::{FILE_ICON, file_icon, file_icon_asset, folder_icon};
pub use fit::{fit, pixels};
pub use hand::{Hand, Off};
pub use heights::{BarSize, RowSize};
pub use highlight::{Spans, highlight, language, preload_highlighting, try_highlight};
pub use hover::{HoldOpen, HoverCard, bind_hover_card_keys, hover_card, hover_card_with_a_button};
pub use icon_sizes::{IconSize, IconSizing};
pub use keys::{Key, KeyKind, key};
pub use lines::{Line, Lined, line};
pub use list_rows::{ListRow, ROWS_INSET, list_row};
pub use mark::{Signal, Size, chat_mark, mark, template_mark, template_mark_size};
#[cfg(any(test, feature = "testing"))]
pub use menus::shown_menu;
pub use menus::{Menu, MenuRow, NoteKind, OpenMenu, RightClickMenu, menu, menu_row};
pub use moving::{Moving, MovingMarks};
pub use pills::{Pill, PillKind, pill};
pub use plan::{plan_colors, plan_texture};
pub use raised::raised;
pub use region::{InRegion, Region};
pub use robot::robot_at_work;
pub use shape::{Corner, EDGE, QUOTE_RULE, Shaped, TAB_LINE};
pub use sheets::{ActionSheet, Sheet, action_sheet, sheet};
pub use space::Space;
pub use switches::{Switch, SwitchKind, switch};
pub use tabs::{Tab, TabWidth, tab};
pub use task_ring::{TaskRing, task_ring};
pub use theme::{apply, hex};
pub use toggles::{Toggle, toggle};
#[cfg(any(test, feature = "testing"))]
pub use tooltips::shown_tooltip;
pub use tooltips::{Tooltipped, tooltip_words};
pub use top_bars::{TopBar, top_bar};
pub use traits::{Input, Reach};
pub use typography::{CodeLines, INLINE_CODE, LIST_ITEM_GAP, MARKDOWN_HEADINGS, PARAGRAPH_GAP, STRONG, Type, Typeset};
pub use videos::{VIDEO_LEAST_WIDTH, Video, VideoShows, length, video, video_bar_height};
pub use word_changes::{Diffed, LineChange, WordStretch, word_changes, word_stretches};
pub use work::{Sign, Work};
