use std::borrow::Cow;

use gpui_kit::{Hsla, Rgba, rgb};
use look::{Strength, Tint, hex};
use merman::svg::DiagramFamilyId;

/// A diagram's text with the colours it gives made ones that suit the pane, since an agent usually picks them for a
/// white page. A box becomes a tint of its fill. A line, a dot or words with a colour but no fill take a lighter one of
/// that hue.
pub(super) fn tinted(text: &str, family: DiagramFamilyId, pane: Hsla) -> String {
    let tinted = text.split_inclusive(['\n', ';']).map(|statement| {
        let first = statement.trim_start().split(|end: char| !end.is_alphanumeric()).next();
        let names: &[&str] = match first {
            Some("classDef" | "linkStyle" | "style") => &[],
            Some("UpdateElementStyle") => &["", "bgColor", "fontColor", "borderColor"],
            Some("UpdateRelStyle") => &["", "", "textColor", "lineColor"],
            Some("box" | "rect") if family == DiagramFamilyId::SEQUENCE => return ground_tinted(statement, pane),
            _ if family == DiagramFamilyId::QUADRANT_CHART && statement.contains(']') => &[],
            _ => return Cow::Borrowed(statement),
        };
        styles_tinted(statement, names, pane).into()
    });
    tinted.collect()
}

/// `names` is what each style sets where the text doesn't say, as in `UpdateRelStyle(app, hub, "red", "blue")`.
fn styles_tinted(statement: &str, names: &[&str], pane: Hsla) -> String {
    let styles = statement.trim_end_matches(|end: char| end == ';' || end.is_whitespace());
    let given = split(styles).into_iter().enumerate().map(|(place, style)| {
        let placed = || Some((*names.get(place)?, style.split('"').nth(1)?));
        (style, named(style).or_else(placed))
    });
    let given: Vec<_> = given.collect();
    let value = |wanted| given.iter().filter_map(|(_, named)| *named).find(|(name, _)| *name == wanted);
    let fill = value("fill").or(value("bgColor")).and_then(|(_, fill)| color(fill));
    let tint = fill.map(|fill| Tint::on(fill, pane));

    let tinted = given.iter().map(|(style, named)| {
        let given = named.and_then(|(name, value)| Some((name, value, color(value)?)));
        let Some((name, value, given)) = given else { return String::from(*style) };
        let color = match (name, tint) {
            ("fill" | "bgColor", Some(tint)) => pane.blend(tint.fill),
            ("stroke" | "borderColor", Some(tint)) => pane.blend(tint.edge),
            ("color" | "fontColor", Some(tint)) => tint.text,
            ("stroke" | "stroke-color" | "color" | "textColor" | "lineColor" | "fontColor" | "borderColor", _) => {
                Tint::on(given, pane).text
            }
            _ => return String::from(*style),
        };
        let start = style.rfind(value).unwrap_or_default();
        format!("{}{}{}", &style[..start], hex(color), &style[start + value.len()..])
    });
    let mut tinted: Vec<_> = tinted.collect();
    // C4 names these differently, and the theme's can be read on a tint.
    if let Some(tint) = tint.filter(|_| value("fill").is_some()) {
        let colors = [("stroke", pane.blend(tint.edge)), ("color", tint.text)];
        let missing = colors.into_iter().filter(|(name, _)| value(name).is_none());
        tinted.extend(missing.map(|(name, color)| format!("{name}:{}", hex(color))));
    }
    tinted.join(",") + &statement[styles.len()..]
}

/// The ground behind part of a sequence diagram, such as `rect rgb(191, 223, 255)` or `box Aqua Team`.
fn ground_tinted(statement: &str, pane: Hsla) -> Cow<'_, str> {
    let ground = statement.trim_start().trim_start_matches(char::is_alphanumeric).trim_start();
    let end = match ground.find(')') {
        Some(end) if ground.starts_with("rgb") || ground.starts_with("hsl") => end + 1,
        _ => ground.find(char::is_whitespace).unwrap_or(ground.len()),
    };
    let Some(color) = color(&ground[..end]) else { return statement.into() };
    // Weaker than a box's fill, since boxes and faint lines are drawn on it.
    let ground_color = pane.blend(Strength::XXSoft.of(Tint::on(color, pane).text));
    let [red, green, blue, _] = u32::from(Rgba::from(ground_color)).to_be_bytes();
    let before = &statement[..statement.len() - ground.len()];
    // A `#` starts a comment here.
    format!("{before}rgb({red}, {green}, {blue}){}", &ground[end..]).into()
}

/// At its commas, other than one before a number, which is in a colour such as `rgb(227, 242, 253)`.
fn split(styles: &str) -> Vec<&str> {
    let mut split = Vec::new();
    let mut start = 0;
    for (comma, _) in styles.match_indices(',') {
        let after = styles[comma + 1..].trim_start();
        if !after.starts_with(|next: char| next == '.' || next.is_ascii_digit()) {
            split.push(&styles[start..comma]);
            start = comma + 1;
        }
    }
    split.push(&styles[start..]);
    split
}

/// What a style sets and to what, such as `fill` in `classDef done fill:#d4edda` or `bgColor` in `$bgColor="#d4edda"`.
fn named(style: &str) -> Option<(&str, &str)> {
    let (name, value) = style.rsplit_once([':', '='])?;
    let name = name.trim_end().rsplit(|start: char| start == '$' || start.is_whitespace()).next()?;
    let value = value.split('"').nth(1).unwrap_or(value);
    Some((name, value.trim().trim_end_matches("!important").trim_end()))
}

fn color(value: &str) -> Option<Hsla> {
    // Mermaid lets a comma in a value be written as `\,`.
    let color = value.replace('\\', "").parse::<svgtypes::Color>().ok().filter(|color| color.alpha != 0)?;
    Some(rgb(u32::from_be_bytes([0, color.red, color.green, color.blue])).into())
}
