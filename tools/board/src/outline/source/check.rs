//! The rule a board's file is held to, kept here and nowhere else, so it's changed in one place. A board's file holds:
//!
//! - `use` lines, but none from the UI kit itself;
//! - one function that takes nothing and returns `Board`, which is the board, and which the `boards` program finds by
//!   its file's name;
//! - helper functions, each taking parameters, as plain names such as `name: &str` or `chosen: bool`, or `_` for one it
//!   doesn't use, such as the reach `each` gives a helper that's drawn at it, and returning a `Part`, which the board
//!   and other helpers call, or give to `each` by name, though none calls itself, however far round.
//!
//! Each function's body is one expression of calls, method calls, arrays, paths and literals. So a board has no `let`,
//! closures, `if`, loops or macros, and no size or colour but a token, so it's the board's parts and never control
//! flow. A helper may `match` on one of its parameters, such as the kind `each` gives it, with each case written out
//! and none for the rest, so each case is a part and a value added to the list doesn't build until the board says what
//! it draws.
//!
//! rustc checks the rest: that each name is one the prelude brings in, and takes what it's given.

use proc_macro2::Span;
use syn::spanned::Spanned as _;
use syn::{Attribute, Expr, ExprMatch, FnArg, Item, ItemFn, Pat, Path, ReturnType, Stmt, Type, UseTree};

use super::code::Code;
use crate::refusal::{Place, Problem, Refusal};

/// What a board's file is.
#[derive(Debug, PartialEq, Eq)]
pub enum Source {
    /// A board, made by the function with this name.
    Board(String),
    /// Not Rust that parses, which rustc says more about than the check could.
    Unparsed,
}

/// Names that make a colour by its value, which a board names by its role instead.
const COLOUR_VALUES: &[&str] = &[
    "rgb",
    "rgba",
    "hsla",
    "hsl",
    "Hsla",
    "Rgba",
    "black",
    "white",
    "red",
    "green",
    "blue",
    "yellow",
    "opaque_grey",
    "transparent_black",
    "transparent_white",
];
/// Conversions, which would turn a number into a size or a colour without naming one.
const CONVERSIONS: &[&str] = &["from", "try_from", "into", "try_into", "default", "new"];
/// Names that make a size from a number, which a board gives as a token.
const SIZES: &[&str] = &["px", "rems", "relative", "size", "point", "bounds"];

/// Refuses a board's source that breaks the rule above. Every refusal is found at once.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "syn's enums are non-exhaustive, and what a board can't have is refused alike"
)]
pub fn check(source: &str) -> Result<Source, Vec<Refusal>> {
    let Ok(file) = syn::parse_file(source) else { return Ok(Source::Unparsed) };
    let mut checking = Checking::default();
    checking.attributes(&file.attrs);
    let mut board = None;
    let mut helpers = Vec::new();
    for item in &file.items {
        match item {
            Item::Use(used) => checking.used(&used.tree),
            Item::Fn(function) if board.is_none() && returns(function, "Board") => {
                checking.function(function, false);
                board = Some(function.sig.ident.to_string());
            }
            Item::Fn(function) if returns(function, "Part") => {
                checking.function(function, true);
                helpers.push(function);
            }
            Item::Fn(function) => checking.refuse(function.sig.span(), Code::Helper(function.sig.ident.to_string())),
            _ => checking.refuse(item.span(), Code::Item(item_kind(item))),
        }
    }
    checking.calls_round(&helpers);
    let Some(board) = board else {
        checking.refused.push(Refusal { at: Place { line: 1, column: 1 }, problem: Problem::Code(Code::NoBoard) });
        return Err(checking.refused);
    };
    if checking.refused.is_empty() { Ok(Source::Board(board)) } else { Err(checking.refused) }
}

#[derive(Default)]
struct Checking {
    refused: Vec<Refusal>,
    /// The parameters of the helper being checked, which a `match` may be on, and none in the board's function.
    parameters: Vec<String>,
}

impl Checking {
    /// Refuses a helper that calls itself, however far round, which would never end.
    fn calls_round(&mut self, helpers: &[&ItemFn]) {
        let names: Vec<String> = helpers.iter().map(|helper| helper.sig.ident.to_string()).collect();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let calls: Vec<Vec<&str>> = helpers
            .iter()
            .map(|helper| {
                let mut found = Vec::new();
                for statement in &helper.block.stmts {
                    if let Stmt::Expr(expr, _) = statement {
                        called(expr, &names, &mut found);
                    }
                }
                found
            })
            .collect();
        for (index, helper) in helpers.iter().enumerate() {
            let mut reached: Vec<&str> = calls[index].clone();
            let mut seen = std::collections::HashSet::new();
            while let Some(next) = reached.pop() {
                if next == names[index] {
                    self.refuse(helper.sig.ident.span(), Code::CallsItself(names[index].to_string()));
                    break;
                }
                if seen.insert(next)
                    && let Some(position) = names.iter().position(|name| *name == next)
                {
                    reached.extend(calls[position].iter().copied());
                }
            }
        }
    }

    fn refuse(&mut self, span: Span, code: Code) {
        let start = span.start();
        // proc-macro2 counts columns from 0.
        let at = Place { line: number(start.line), column: number(start.column) + 1 };
        self.refused.push(Refusal { at, problem: Problem::Code(code) });
    }

    /// Only comments that document, as `//!` and `///` are.
    fn attributes(&mut self, attributes: &[Attribute]) {
        for attribute in attributes.iter().filter(|attribute| !attribute.path().is_ident("doc")) {
            self.refuse(attribute.span(), Code::Other("attributes"));
        }
    }

    fn used(&mut self, tree: &UseTree) {
        let root = match tree {
            UseTree::Path(path) => path.ident.to_string(),
            UseTree::Name(name) => name.ident.to_string(),
            UseTree::Rename(rename) => rename.ident.to_string(),
            UseTree::Glob(_) => return,
            UseTree::Group(group) => return group.items.iter().for_each(|tree| self.used(tree)),
        };
        if root.starts_with("gpui") {
            self.refuse(tree.span(), Code::Kit(root));
        }
    }

    /// The board's function, which takes nothing, or a helper, which takes plain parameters.
    fn function(&mut self, function: &ItemFn, helper: bool) {
        self.attributes(&function.attrs);
        let signature = &function.sig;
        if !signature.generics.params.is_empty() || (!helper && !signature.inputs.is_empty()) {
            self.refuse(signature.span(), Code::Signature);
        }
        for input in &signature.inputs {
            if !plain(input) {
                self.refuse(input.span(), Code::Other("parameters but plain names, such as `name: &str`, or `_`"));
            }
        }
        self.parameters = signature.inputs.iter().filter_map(named).collect();
        let statements = &function.block.stmts;
        if let [Stmt::Expr(expr, None)] = statements.as_slice() {
            return self.expr(expr);
        }
        if statements.is_empty() {
            self.refuse(function.block.span(), Code::Statement);
        }
        for statement in statements {
            match statement {
                Stmt::Local(local) => self.refuse(local.span(), Code::Let),
                Stmt::Item(Item::Fn(helper)) => self.refuse(helper.span(), Code::Inner(helper.sig.ident.to_string())),
                Stmt::Item(item) => self.refuse(item.span(), Code::Item(item_kind(item))),
                Stmt::Macro(called) => self.refuse(called.span(), Code::Macro(name(&called.mac.path))),
                Stmt::Expr(expr, ended) => {
                    if ended.is_some() {
                        self.refuse(expr.span(), Code::Statement);
                    }
                    self.expr(expr);
                }
            }
        }
    }

    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "syn's enums are non-exhaustive, and what a board can't have is refused alike"
    )]
    fn expr(&mut self, expr: &Expr) {
        match expr {
            Expr::Call(call) => {
                let Expr::Path(called) = &*call.func else {
                    return self.refuse(call.func.span(), Code::Other("call of what has no name"));
                };
                self.path(&called.path, true);
                call.args.iter().for_each(|arg| self.expr(arg));
            }
            Expr::MethodCall(call) => {
                // A method is said of a part, a component or a token, so `[…].map(…)` and `44.0.into()` aren't.
                if !matches!(unwrapped(&call.receiver), Expr::Call(_) | Expr::MethodCall(_) | Expr::Path(_)) {
                    self.refuse(call.receiver.span(), Code::OnAValue);
                }
                if CONVERSIONS.contains(&call.method.to_string().as_str()) {
                    self.refuse(call.method.span(), Code::Conversion(call.method.to_string()));
                }
                if call.method == "of" && !matches!(call.args.first().map(unwrapped), Some(Expr::Array(_))) {
                    self.refuse(call.args.span(), Code::NotHeld);
                }
                self.expr(&call.receiver);
                call.args.iter().for_each(|arg| self.expr(arg));
            }
            Expr::Path(path) => self.path(&path.path, false),
            Expr::Array(array) => array.elems.iter().for_each(|each| self.expr(each)),
            Expr::Paren(paren) => self.expr(&paren.expr),
            Expr::Group(group) => self.expr(&group.expr),
            Expr::Lit(_) => {}
            Expr::Struct(made) if COLOUR_VALUES.contains(&name(&made.path).as_str()) => {
                self.refuse(made.span(), Code::ColourValue(name(&made.path)));
            }
            Expr::Macro(called) => self.refuse(called.span(), Code::Macro(name(&called.mac.path))),
            Expr::Match(matched) => self.matched(matched),
            other => self.refuse(other.span(), refused(other)),
        }
    }

    /// A helper's `match` on one of its parameters, each case a value written out and what it draws.
    fn matched(&mut self, matched: &ExprMatch) {
        if self.parameters.is_empty() {
            return self.refuse(matched.match_token.span, Code::Match);
        }
        let on_a_parameter = matches!(unwrapped(&matched.expr), Expr::Path(path)
            if path.path.get_ident().is_some_and(|ident| self.parameters.contains(&ident.to_string())));
        if !on_a_parameter {
            self.refuse(matched.expr.span(), Code::MatchOn);
        }
        for arm in &matched.arms {
            if !written_out(&arm.pat) {
                self.refuse(arm.pat.span(), Code::CatchAll);
            }
            self.expr(&arm.body);
        }
    }

    /// A path reached for itself, or `called`.
    fn path(&mut self, path: &Path, called: bool) {
        let first = path.segments.first().map_or_else(String::new, |segment| segment.ident.to_string());
        let last = name(path);
        if first.starts_with("gpui") {
            self.refuse(path.span(), Code::Kit(first));
        } else if called && CONVERSIONS.contains(&last.as_str()) {
            self.refuse(path.span(), Code::Conversion(last));
        } else if called && SIZES.contains(&last.as_str()) {
            self.refuse(path.span(), Code::Size(last));
        } else if COLOUR_VALUES.contains(&last.as_str()) {
            self.refuse(path.span(), Code::ColourValue(last));
        }
    }
}

/// A parameter's name, for one that has one rather than `_`.
fn named(input: &FnArg) -> Option<String> {
    let FnArg::Typed(typed) = input else { return None };
    let Pat::Ident(name) = &*typed.pat else { return None };
    Some(name.ident.to_string())
}

/// Whether a case names its values, such as `ChipKind::File` or `ChipKind::Issue | ChipKind::PullRequest`, rather than
/// taking the rest, as `_` or a name does, or holding an `if`.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "syn's enums are non-exhaustive, and every other pattern takes more than the values it names"
)]
fn written_out(pattern: &Pat) -> bool {
    match pattern {
        Pat::Path(_) | Pat::Lit(_) => true,
        Pat::Or(either) => either.cases.iter().all(written_out),
        Pat::Paren(inside) => written_out(&inside.pat),
        _ => false,
    }
}

/// Whether a parameter is a plain name with its type, such as `name: &str`, or `_` with its type.
fn plain(input: &FnArg) -> bool {
    let FnArg::Typed(typed) = input else { return false };
    let named = matches!(&*typed.pat, Pat::Ident(name) if name.mutability.is_none() && name.by_ref.is_none() && name.subpat.is_none());
    named || matches!(&*typed.pat, Pat::Wild(_))
}

/// Without the parentheses around it.
#[expect(clippy::wildcard_enum_match_arm, reason = "only parentheses and groups wrap another expression")]
fn unwrapped(expr: &Expr) -> &Expr {
    match expr {
        Expr::Paren(paren) => unwrapped(&paren.expr),
        Expr::Group(group) => unwrapped(&group.expr),
        other => other,
    }
}

/// What it is, for an expression that's none of the board's.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "syn's enums are non-exhaustive, and what a board can't have is refused alike"
)]
fn refused(expr: &Expr) -> Code {
    match expr {
        Expr::Closure(_) => Code::Closure,
        Expr::If(_) | Expr::Let(_) => Code::If,
        Expr::Match(_) => Code::Match,
        Expr::ForLoop(_) => Code::Repeats("for"),
        Expr::While(_) => Code::Repeats("while"),
        Expr::Loop(_) => Code::Repeats("loop"),
        Expr::Block(_) | Expr::Unsafe(_) | Expr::Const(_) | Expr::Async(_) => Code::Other("blocks, `{ … }`"),
        Expr::Struct(_) => Code::Other("struct literals"),
        Expr::Binary(_) | Expr::Unary(_) => Code::Other("arithmetic or comparisons"),
        Expr::Field(_) => Code::Other("fields read, as `.name` with no call"),
        Expr::Index(_) => Code::Other("indexing, `[i]`"),
        Expr::Cast(_) => Code::Other("casts with `as`"),
        Expr::Range(_) => Code::Other("ranges"),
        Expr::Tuple(_) => Code::Other("tuples"),
        Expr::Repeat(_) => Code::Other("repeated arrays, `[x; n]`"),
        Expr::Reference(_) | Expr::RawAddr(_) => Code::Other("references, `&`"),
        _ => Code::Other("expression like this"),
    }
}

fn returns(function: &ItemFn, what: &str) -> bool {
    let ReturnType::Type(_, returned) = &function.sig.output else { return false };
    matches!(&**returned, Type::Path(path) if name(&path.path) == what)
}

/// The helpers `expr` calls by name, of `helpers`.
#[expect(clippy::wildcard_enum_match_arm, reason = "the check refuses every other expression, so none holds a call")]
fn called<'a>(expr: &Expr, helpers: &[&'a str], found: &mut Vec<&'a str>) {
    match expr {
        Expr::Call(call) => {
            if let Expr::Path(called) = &*call.func
                && let Some(helper) = helpers.iter().find(|helper| called.path.is_ident(**helper))
            {
                found.push(helper);
            }
            call.args.iter().for_each(|arg| self::called(arg, helpers, found));
        }
        Expr::MethodCall(call) => {
            self::called(&call.receiver, helpers, found);
            call.args.iter().for_each(|arg| self::called(arg, helpers, found));
        }
        // Named and not called, it's given to `each`, which calls it.
        Expr::Path(named) => {
            if let Some(helper) = helpers.iter().find(|helper| named.path.is_ident(**helper)) {
                found.push(helper);
            }
        }
        Expr::Array(array) => array.elems.iter().for_each(|each| self::called(each, helpers, found)),
        Expr::Match(matched) => matched.arms.iter().for_each(|arm| self::called(&arm.body, helpers, found)),
        Expr::Paren(paren) => self::called(&paren.expr, helpers, found),
        Expr::Group(group) => self::called(&group.expr, helpers, found),
        _ => {}
    }
}

fn name(path: &Path) -> String {
    path.segments.last().map_or_else(String::new, |segment| segment.ident.to_string())
}

#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "syn's enums are non-exhaustive, and what a board can't have is refused alike"
)]
fn item_kind(item: &Item) -> &'static str {
    match item {
        Item::Const(_) => "a `const`",
        Item::Static(_) => "a `static`",
        Item::Struct(_) | Item::Enum(_) | Item::Union(_) | Item::Type(_) => "a type",
        Item::Impl(_) | Item::Trait(_) | Item::TraitAlias(_) => "an `impl` or a trait",
        Item::Mod(_) => "a module",
        Item::Macro(_) => "a macro",
        Item::ExternCrate(_) | Item::ForeignMod(_) => "an `extern`",
        _ => "an item",
    }
}

fn number(counted: usize) -> u32 {
    u32::try_from(counted).unwrap_or(u32::MAX)
}
