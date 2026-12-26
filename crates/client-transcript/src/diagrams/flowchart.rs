use std::borrow::Cow;
use std::collections::HashSet;
use std::fmt::Write as _;

use gpui_kit::{Hsla, rgb};
use look::{Tint, hex};
use merman::svg::{DiagramFamilyId, RenderResult, SvgPostprocessContext, SvgPostprocessor};
use simplecss::DeclarationTokenizer;
use usvg::roxmltree::{Document, Node};

pub(super) struct Tints(pub(super) Hsla);

impl SvgPostprocessor for Tints {
    fn name(&self) -> &'static str {
        "flowchart-tints"
    }

    fn process<'a>(&self, svg: Cow<'a, str>, ctx: &SvgPostprocessContext<'_>) -> RenderResult<Cow<'a, str>> {
        if ctx.family_id() != Some(DiagramFamilyId::FLOWCHART) {
            return Ok(svg);
        }
        Ok(match tinted(&svg, self.0) {
            Some(changed) => Cow::Owned(changed),
            None => svg,
        })
    }
}

// Merman puts both a class's and an inline style's fill on the shape. The label's CSS color needn't reach
// SVG text, which takes its ink from fill. Give the shape and its text one rule each per distinct colour.
fn tinted(svg: &str, pane: Hsla) -> Option<String> {
    let doc = Document::parse(svg).ok()?;
    // Mermaid makes the ground behind the words on a line half see-through, so the line shows through them.
    let mut rules = String::from(".edgeLabel rect{opacity:1!important;}");
    let mut seen = HashSet::new();
    let mut output = String::new();
    let mut start = 0;
    for node in doc.descendants() {
        let Some(kind) = node.attribute_node("data-et").filter(|kind| kind.value() == "node") else { continue };
        let Some(color) = node.children().find_map(fill) else { continue };
        let at = kind.range().start;
        output.push_str(&svg[start..at]);
        write!(output, r#"data-tint="{color:06x}" "#).ok()?;
        start = at;

        if seen.insert(color) {
            let tint = Tint::on(rgb(color).into(), pane);
            let fill = hex(pane.blend(tint.fill));
            let edge = hex(pane.blend(tint.edge));
            let text = hex(tint.text);
            let selector = format!(r#"[data-tint="{color:06x}"]"#);
            write!(rules, "{selector} .label-container{{fill:{fill}!important;stroke:{edge}!important;}}").ok()?;
            write!(rules, "{selector} text,{selector} tspan{{fill:{text}!important;}}").ok()?;
        }
    }
    output.push_str(&svg[start..]);
    // usvg takes the first important declaration, including when a Mermaid class sets its own text fill.
    let style = doc.descendants().find(|node| node.has_tag_name("style"))?;
    output.insert_str(style.first_child()?.range().start, &rules);
    Some(output)
}

fn fill(node: Node<'_, '_>) -> Option<u32> {
    let style = node.attribute("style")?;
    let fill = DeclarationTokenizer::from(style).find(|declaration| declaration.name == "fill")?;
    let color = fill.value.parse::<svgtypes::Color>().ok()?;
    (color.alpha != 0).then(|| u32::from_be_bytes([0, color.red, color.green, color.blue]))
}
