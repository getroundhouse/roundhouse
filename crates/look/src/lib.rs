//! How the app looks, everywhere it's drawn: the foundations, and the components screens are built from. It's a
//! separate crate since the apps and `client-transcript` both draw with it, and `client-transcript` can't depend on an
//! app.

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
mod dialogs;
mod dimensions;
mod empty_states;
mod fan;
mod fields;
mod file_icons;
mod find_bar;
mod hand;
mod heights;
mod highlight;
mod hover;
mod icon_sizes;
mod integration_icons;
mod keys;
mod lines;
mod list_rows;
mod mark;
mod menus;
pub mod motion;
mod moving;
mod named;
pub mod on_boards;
mod over;
mod pills;
mod pixels;
mod plan;
mod read_aloud;
mod region;
mod robot;
mod server_icons;
mod shape;
mod sheets;
mod small_fan;
mod space;
#[cfg(test)]
mod spec_table;
mod surfaces;
mod switches;
mod tabs;
mod task_ring;
mod theme;
mod toasts;
mod toggles;
mod tooltips;
mod top_bars;
mod typography;
mod videos;
mod waiting_mark;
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
pub use cards::{Card, CardHeading, CardKind, CardWidth, card, card_heading, transcript_card};
pub use chips::{
    Chip, ChipKind, ChipSize, GithubState, IssueState, ProposalStands, PullRequestState, chip, proposal_chip,
    unresolved_chip,
};
pub use clock::{
    ago, changes_in_ms, date, date_and_time, day_ago, day_and_time, days_apart, hold_still, local_time, months_apart,
    next_day_at_ms, now_ms, time_of_day,
};
pub use colors::{Color, Colors, Strength, Tint, colors};
#[cfg(any(test, feature = "testing"))]
pub use colors::{Grey, NamedColor};
pub use control_sizes::ControlSize;
pub use controls::{
    Button, ButtonKind, MenuButton, Side, Sizing, button, compact_icon_button, glyph_button, icon_button,
    pending_action, preview_overhang, removable_preview, select, stop_button,
};
pub use copy::{copy_button, copy_button_shown_while_over, in_the_cutout};
pub use counts::{Count, CountKind, LinesChanged, LinesKind, count, lines_changed};
#[cfg(any(test, feature = "testing"))]
pub use dialogs::shown_dialog;
pub use dialogs::{
    Dialog, DialogWidth, PlainDialog, close_dialog, close_every_dialog, dialog, dialog_open, open_dialog,
    open_plain_dialog, plain_dialog,
};
pub use dimensions::{Around, Combination, DrawnFor, Input, Reach, Width};
pub use empty_states::{Empty, EmptyKind, NothingToShow, empty, nothing_to_show};
pub use fields::{Field, FieldKind, FieldNote, field};
pub use file_icons::{FILE_ICON, file_icon, file_icon_asset, folder_icon};
pub use find_bar::{Counted, FindBar, FindStep, Found, find_bar};
pub use hand::{Hand, Off};
pub use heights::{BarSize, RowSize};
pub use highlight::{Spans, highlight, highlight_file, language, preload_highlighting, try_highlight};
pub use hover::{HoldOpen, HoverCard, bind_hover_card_keys, hover_card, hover_card_with_a_button};
pub use icon_sizes::{IconSize, IconSizing};
pub use integration_icons::integration_icon;
pub use keys::{Key, KeyKind, key};
pub use lines::{Line, Lined, line};
pub use list_rows::{ListRow, ROWS_INSET, checkbox, list_row};
pub use mark::{Signal, Size, chat_mark, mark, template_mark, template_mark_size};
#[cfg(any(test, feature = "testing"))]
pub use menus::shown_menu;
pub use menus::{Menu, MenuRow, NoteKind, OpenMenu, RightClickMenu, menu, menu_row};
pub use moving::{Moving, MovingMarks};
pub use over::{over, sliding_panel};
pub use pills::{Pill, PillKind, pill};
pub use pixels::pixels;
pub use plan::{plan_colors, plan_texture};
pub use read_aloud::read_aloud_button;
pub use region::{InRegion, Region};
pub use robot::robot_at_work;
pub use server_icons::BuiltInIcon;
pub use shape::{Corner, EDGE, QUOTE_RULE, Shaped, TAB_LINE};
pub use sheets::{ActionSheet, Sheet, action_sheet, sheet};
pub use space::Space;
pub use surfaces::{Surfaces, surfaces};
pub use switches::{Switch, SwitchKind, switch};
pub use tabs::{Tab, TabWidth, tab};
pub use task_ring::{TaskRing, task_ring};
pub use theme::{apply, hex};
pub use toasts::{Toast, ToastKind, toast};
pub use toggles::{Toggle, toggle};
#[cfg(any(test, feature = "testing"))]
pub use tooltips::shown_tooltip;
pub use tooltips::{Tooltipped, shown_beside, tooltip_words};
pub use top_bars::{TopBar, top_bar};
pub use typography::{CodeLines, INLINE_CODE, LIST_ITEM_GAP, MARKDOWN_HEADINGS, PARAGRAPH_GAP, STRONG, Type, Typeset};
pub use videos::{VIDEO_LEAST_WIDTH, Video, VideoShows, length, video, video_bar_height};
pub use waiting_mark::{WaitingMark, waiting_mark};
pub use word_changes::{Diffed, LineChange, WordStretch, word_changes, word_stretches};
pub use work::{Sign, Work};
