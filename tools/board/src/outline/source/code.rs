use std::fmt;

/// What a board's file can't have, since each turns the board into code: it's the board's parts, one on each line, each
/// value a token.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Code {
    Let,
    /// A function that's neither the board nor a helper returning a part, by its name.
    Helper(String),
    /// A function written inside another, by its name.
    Inner(String),
    /// A helper that calls itself, however far round, by its name.
    CallsItself(String),
    Closure,
    If,
    /// A `match` in the board's function, rather than in a helper.
    Match,
    /// A helper's `match` on what isn't one of its parameters.
    MatchOn,
    /// A case of a `match` that takes the rest, as `_` or a name does, or has an `if`.
    CatchAll,
    /// `for`, `while` or `loop`, as written.
    Repeats(&'static str),
    /// A macro call, by its name, such as `vec`.
    Macro(String),
    /// An item besides `use` and the board's function, such as a `const`.
    Item(&'static str),
    /// A size made from a number, by what made it, such as `px`.
    Size(String),
    /// A colour by its value, by what made it, such as `rgb` or `Hsla`.
    ColourValue(String),
    /// The UI kit itself, by the name it was reached by.
    Kit(String),
    /// Anything else that isn't calls, arrays, paths and literals, said as what it is, such as `a struct literal`.
    Other(&'static str),
    /// A conversion, by its name, such as `into`, which makes a value without naming its token.
    Conversion(String),
    /// A method said of an array or a literal, such as `[…].map(…)` or `44.0.into()`, rather than of a part.
    OnAValue,
    /// `.of` given what isn't an array of parts written out.
    NotHeld,
    /// The board's function holds more than the one expression that makes the board.
    Statement,
    NoBoard,
    /// The board's function takes something, or returns something other than a board.
    Signature,
}

impl fmt::Display for Code {
    #[expect(clippy::too_many_lines, reason = "a flat match, each arm the one message of its refusal")]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        const EACH_ON_A_LINE: &str = "Write each part where it goes, one to a line";
        match self {
            Code::Let => write!(
                f,
                "a board has no `let`. Write the part where it goes, and give it an ID with `.id(\"…\")` if a note \
                 is pinned to it"
            ),
            Code::Helper(name) => write!(
                f,
                "`{name}` is neither the board's function nor a helper. A helper takes its parameters and returns a \
                 `Part`, such as `fn ws_row(name: &str, chosen: bool) -> Part`"
            ),
            Code::Inner(name) => {
                write!(f, "`{name}` is written inside another function. Write a helper beside the board's function")
            }
            Code::CallsItself(name) => write!(
                f,
                "`{name}` calls itself, so it would never end. A board has no loops: write each part where it goes"
            ),
            Code::Closure => write!(f, "a board has no closures. {EACH_ON_A_LINE}"),
            Code::If => write!(f, "a board has no `if`. Write the case the board shows, or a part for each case"),
            Code::Match => write!(
                f,
                "the board's function has no `match`. A helper can match on one of its parameters, such as the kind \
                 `each` gives it, with a case for each value"
            ),
            Code::MatchOn => {
                write!(f, "a `match` is on one of its helper's parameters, by its name, such as `match kind {{ … }}`")
            }
            Code::CatchAll => write!(
                f,
                "a `match` names each case's values, with no `_`, no name that takes the rest and no `if`, so a value \
                 added to the list doesn't build until the board says what it draws"
            ),
            Code::Repeats(word) => {
                write!(f, "a board has no `{word}`. {EACH_ON_A_LINE}, such as each state of a row on its own line")
            }
            Code::Macro(name) => write!(
                f,
                "a board has no macros, and `{name}!` is one. Write words as a string, such as `\"Retry\"`, and what \
                 a part holds in `.of([…])`"
            ),
            Code::Item(what) => {
                write!(f, "a board's file holds `use` lines and one function, the board, and this is {what}")
            }
            Code::Size(name) => write!(
                f,
                "`{name}(…)` makes a size from a number. Use a token, such as `Space::Small`, or for a width or a height \
                 a `Length`, such as `Length::Fill`, or a whole number of points, such as `.width(44)`"
            ),
            Code::ColourValue(name) => {
                write!(f, "`{name}` is a colour by its value. Use a role, such as `Color::text_muted()`")
            }
            Code::Kit(name) => write!(
                f,
                "a board names nothing in `{name}` itself. Use the board's parts and the components of `look` and \
                 `client_transcript`, which `use board::prelude::*;` brings in"
            ),
            Code::Other(what) => write!(
                f,
                "a board has no {what}. It's calls, method calls, arrays, paths and literals, such as \
                 `text(\"2 of 14\").ink(Color::text_faint())`"
            ),
            Code::Conversion(name) => write!(
                f,
                "a board has no conversions, and `{name}` is one. Name the token itself, such as `Space::Small`, \
                 `Color::edge()` or `Length::Fill`"
            ),
            Code::OnAValue => write!(
                f,
                "a method goes on a part, a component or a token, not on an array or a literal. Write each part on \
                 its own line, and a size or a colour as a token, such as `Space::Small` or `Color::edge()`"
            ),
            Code::NotHeld => write!(
                f,
                "`.of` takes the parts it holds written out, as `.of([text(\"A\"), text(\"B\")])`, each on its own \
                 line"
            ),
            Code::Statement => write!(
                f,
                "the board's function holds one expression, `board(\"…\").of([…])`, with nothing before it or after it"
            ),
            Code::NoBoard => {
                write!(
                    f,
                    "a board's file holds one function that returns the board, named as the file is, such as `pub fn \
                     something_went_wrong() -> Board` in `something-went-wrong.rs`"
                )
            }
            Code::Signature => {
                write!(f, "the board's function takes nothing and returns `Board`, such as `pub fn search() -> Board`")
            }
        }
    }
}
