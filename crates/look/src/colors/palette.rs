use gpui_kit::{App, Global, Hsla, rgba};

use super::contrast::Contrast;
use super::made::Made::{Grey, Text, Tint, Wash};
use super::made::{Recipe, color};
#[cfg(any(test, feature = "testing"))]
use super::named::NamedColor;
use super::ramp::{Chroma, Lightness, Ramp, Stop};
use super::srgb::Srgb;
use super::strength::Strength;

/// Makes the struct, the list of every role, a role named by itself, and the dark theme from one list of roles, so they
/// can't disagree about which roles there are.
macro_rules! colors {
    ($($group:literal { $($(#[doc = $doc:literal])+ $role:ident = $made:expr,)+ })+) => {
        /// The colours of the theme the app draws with, which [`colors`](fn@crate::colors) gives.
        #[derive(Clone, Debug, PartialEq)]
        pub struct Colors {
            $($($(#[doc = $doc])+ pub $role: Hsla,)+)+
        }

        impl Colors {
            pub fn dark() -> Self {
                Self { $($($role: color($made, &DARK),)+)+ }
            }

            #[cfg(any(test, feature = "testing"))]
            pub fn roles(&self) -> Vec<NamedColor> {
                vec![$($(NamedColor {
                    group: $group,
                    name: stringify!($role),
                    color: self.$role,
                    made: super::made::Made::from($made),
                },)+)+]
            }
        }

        impl Color {
            $($($(#[doc = $doc])+ pub fn $role() -> Self {
                Color(|colors| colors.$role)
            })+)+
        }
    };
}

/// A role of [`Colors`] named by itself, such as `Color::text_muted()`, for what says which colour something is drawn
/// in before there's a theme to take it from, as a design's board does.
#[derive(Clone, Copy, Debug)]
pub struct Color(fn(&Colors) -> Hsla);

impl Color {
    /// The role's colour in the theme `colors` is.
    pub fn of(self, colors: &Colors) -> Hsla {
        (self.0)(colors)
    }
}

/// Whose hue the greys take.
const BRAND: Srgb = Srgb::from_hex(0xd0_8a5c);
// Roles that mean different things but look alike take one colour, written once, so they change together until one
// is given a different colour.
const AMBER: Srgb = Srgb::from_hex(0xe9_b24c);
const GREEN: Srgb = Srgb::from_hex(0x6c_c488);
const RED: Srgb = Srgb::from_hex(0xee_6f64);
/// The darkest, so everything else is lighter than the page.
const PAGE: Stop = Stop(0);
const SIDEBAR: Stop = Stop(1);
/// A status sits as far above the sidebar as an inset does above the page.
const INSET_STEPS: u8 = 2;
/// Where body text reads best.
const TEXT: Contrast = Contrast(92.0);
pub(super) const MUTED: Contrast = Contrast(60.0);
const PROMPT: f64 = 0.18;
/// The dark theme's recipe, so tuning the palette is changing one of these: eleven stops on the brand's hue, at a
/// chroma faint enough to read as warm rather than coloured.
pub(super) const DARK: Recipe = Recipe {
    greys: Ramp {
        tint: BRAND,
        chroma: Chroma(0.0105),
        darkest: Lightness(0.175),
        lightest: Lightness(0.304),
        stops: 11,
    },
    page: PAGE,
    brand: BRAND,
    text: TEXT,
};

colors! {
    "Surfaces" {
        /// The workspace's pane and the window's ground.
        pane = Grey(PAGE),
        /// The sidebars.
        sidebar = Grey(SIDEBAR),
        /// A dialog, so what's in it is lighter than it, as what's on the pane is.
        dialog = Grey(PAGE),
        /// What's set into a surface, such as the composer or a call's output.
        inset = Grey(Stop(PAGE.0 + INSET_STEPS)),
        /// A status in the sidebar, such as an update waiting to install.
        sidebar_status = Grey(Stop(SIDEBAR.0 + INSET_STEPS)),
        /// What opens over the rest, such as a menu, a tooltip or a hover card.
        over = Grey(Stop(3)),
        /// What's raised where it sits, such as a pill or a file's header.
        raised = Grey(Stop(6)),
        /// Behind code within a line of text, which the kit draws as its accent.
        inline_code = Grey(Stop(7)),
        /// A prompt's bubble, so what was asked is easy to find when scrolling past the agent's work.
        prompt = Wash(PROMPT),
        /// The top of the app icon's tile, which fades down to the pane's colour.
        icon_tile_top = 0x211d_1bff,
    }
    "Under the pointer, pressed or chosen" {
        /// A call's line under the pointer.
        line_hover = Grey(Stop(2)),
        /// Something raised, under the pointer.
        raised_hover = Grey(Stop(8)),
        /// Something raised, pressed.
        raised_pressed = Grey(Stop(10)),
    }
    "Edges and the shadow" {
        /// The one thin edge that separates.
        edge = Grey(Stop(8)),
        /// The edge of something to use, such as the composer or a field.
        control_edge = Grey(Stop(10)),
        /// Under what opens over the rest, at the strengths `look::over` gives it.
        shadow = 0x0000_00ff,
    }
    "Text" {
        /// What to read.
        text = Text(TEXT),
        /// What's secondary, such as details beside the main text.
        text_muted = Text(MUTED),
        /// Quieter than muted, such as line numbers and hints.
        text_faint = Text(Contrast(30.0)),
    }
    "Buttons" {
        /// A button with an edge, such as a dialog's Cancel.
        button = Grey(Stop(4)),
        /// The one main action an area has, such as Send.
        main = Text(Contrast(97.0)),
        /// The main action under the pointer.
        main_hover = Text(Contrast(107.0)),
        /// The main action pressed.
        main_pressed = Text(Contrast(83.0)),
        /// What's on the main action, and on any other light fill.
        on_main = Grey(Stop(2)),
    }
    "The brand" {
        /// The brand's copper, such as keyboard focus and the caret. Never a status.
        brand = BRAND,
        /// The line under the tab showing, and, faint, what's found.
        current = Tint(Contrast(72.0)),
        /// A link in text.
        link = Tint(Contrast(58.0)),
        /// A link under the pointer.
        link_hover = Tint(Contrast(69.0)),
    }
    "What happened" {
        /// The card that needs you, such as an approval.
        needs_you = AMBER,
        /// A warning, such as setup that failed.
        warning = AMBER,
        /// Something ready, or done.
        done = GREEN,
        /// The agent stopped short.
        stopped = RED,
        /// Something else that went wrong, such as a call that failed.
        error = RED,
        /// Context that needs no action.
        information = Text(MUTED),
        /// Lines and counts added to a file.
        added = GREEN,
        /// Lines and counts removed from a file.
        removed = RED,
        /// A file that's changed, and what changed in an image.
        modified = AMBER,
    }
    // In GitHub's colours on a dark background, but for an open one, which is the app's own green.
    "A pull request" {
        /// Open.
        pr_open = GREEN,
        /// Merged.
        pr_merged = 0xa371_f7ff,
        /// Closed: muted, so it doesn't read as the agent stopping short.
        pr_closed = 0xb960_5aff,
        /// A draft.
        pr_draft = 0x8b94_9eff,
        /// Waiting on GitHub, such as for a place in the merge queue.
        pr_queued = 0xd299_22ff,
    }
    "The window" {
        /// Windows' close button under the pointer, as Windows draws its close buttons.
        windows_close = 0xc42b_1cff,
        /// The glyph on Windows' close button under the pointer.
        on_windows_close = 0xffff_ffff,
    }
    // Code is in Visual Studio's Dark+, with `text` for its plain colour, so code is as warm as the words around it.
    "Code" {
        /// A keyword, such as `if`, `return` or `use`.
        code_keyword = 0xc586_c0ff,
        /// A word that declares or is built in, such as `self`, `u32` or `true`, a markup tag's name, and a heading.
        code_storage = 0x569c_d6ff,
        /// A comment.
        code_comment = 0x608b_4eff,
        /// A string.
        code_string = 0xd69d_85ff,
        /// An escape in a string, such as `\n`.
        code_escape = 0xe3bb_abff,
        /// A number.
        code_number = 0xb5ce_a8ff,
        /// A constant.
        code_constant = 0xb4ce_a8ff,
        /// A function's name where it's declared or called.
        code_function = 0xdcdc_aaff,
        /// A type's name, and the class one inherits.
        code_type = 0x4ec9_b0ff,
        /// A variable, property or label.
        code_variable = 0x9cdc_feff,
        /// An attribute's name in markup or code.
        code_attribute = 0x92ca_f4ff,
        /// A markup doctype.
        code_tag = 0x8080_80ff,
        /// A preprocessor's line, such as `#include`.
        code_preprocessor = 0x9b9b_9bff,
    }
}

impl Global for Colors {}

/// As strongly as the kit lets a selection show.
const SELECTION: Strength = Strength::Strong;
/// Faint, so the matches read as a trail through the text without hiding it.
const FOUND: Strength = Strength::Medium;
const FOUND_HERE: Strength = Strength::XStrong;
/// Much, so it reads as out of reach.
const DIM: Strength = Strength::XStrong;
const THUMB: Strength = Strength::Soft;
const THUMB_UNDER_POINTER: Strength = Strength::Medium;

impl Colors {
    pub fn selection(&self) -> Hsla {
        SELECTION.of(self.brand)
    }

    pub fn found(&self) -> Hsla {
        FOUND.of(self.current)
    }

    pub fn found_here(&self) -> Hsla {
        FOUND_HERE.of(self.brand)
    }

    pub fn dim(&self) -> Hsla {
        DIM.of(self.shadow)
    }

    pub fn scroll_thumb(&self) -> Hsla {
        THUMB.of(self.text)
    }

    pub fn scroll_thumb_hover(&self) -> Hsla {
        THUMB_UNDER_POINTER.of(self.text)
    }
}

/// `apply` installs them, with the theme.
pub fn colors(cx: &App) -> &Colors {
    cx.global::<Colors>()
}

/// A byte at a time, as the kit makes one from `#rrggbbaa`, so a role and the kit's theme give exactly the same colour.
pub(super) fn hsla(value: u32) -> Hsla {
    rgba(value).into()
}
