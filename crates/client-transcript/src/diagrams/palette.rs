use std::sync::Arc;

use gpui_kit::{App, Global, Hsla, rgb};
use serde_json::{Value, json};

struct Kept {
    colors: look::Colors,
    palette: Palette,
}

impl Global for Kept {}

/// Part of what a diagram's picture is kept by, so a diagram is drawn again when the app's colours change.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Palette {
    /// Merman's theme, but for its font, which is found off the app's thread.
    theme: Arc<Value>,
    /// JSON's and YAML's colours, which are drawn without the theme.
    json: Arc<Value>,
    /// What the colours are made to be read on.
    pub(crate) pane: Hsla,
    pub(super) flow: Hsla,
}

impl Palette {
    /// Made again only when they change, since each diagram drawn asks for them.
    pub(crate) fn of(cx: &mut App) -> Self {
        let colors = look::colors(cx);
        if let Some(kept) = cx.try_global::<Kept>().filter(|kept| kept.colors == *colors) {
            return kept.palette.clone();
        }
        let kept = Kept { colors: colors.clone(), palette: Self::from(colors) };
        let palette = kept.palette.clone();
        cx.set_global(kept);
        palette
    }

    pub(super) fn from(colors: &look::Colors) -> Self {
        Self {
            theme: Arc::new(theme(colors)),
            json: Arc::new(for_json(colors)),
            pane: colors.pane,
            flow: colors.text_faint,
        }
    }

    pub(super) fn theme(&self, family: &str) -> Value {
        let mut theme = Value::clone(&self.theme);
        let fonts = [family, "sans-serif"];
        theme["typography"] = json!({
            "sans": fonts, "serif": fonts, "mono": fonts,
            "body_family": "sans", "title_family": "sans", "code_family": "sans",
            "base_size_px": 14, "title_weight": 600, "label_weight": 400,
        });
        theme
    }

    pub(super) fn json(&self) -> &Value {
        &self.json
    }
}

/// Series in turn, starting from the brand's copper, in an order that keeps neighbours apart for someone colour-blind.
const SERIES: [u32; 12] = [
    0xd0_8a5c, 0x40_78b0, 0x12_aea8, 0xab_556b, 0x68_ab6b, 0x85_71bd, 0x9b_7c19, 0xe0_9aa8, 0x8f_bbe6, 0xe3_c27a,
    0x7f_d6cf, 0xb9_a9e6,
];

/// How much of its series' colour a box or a bar is filled with. Its edge has all of it.
pub(super) const TINT: f32 = 0.34;

fn theme(colors: &look::Colors) -> Value {
    let hex = look::hex;
    let over = |color: Hsla, a: f32| hex(colors.pane.blend(Hsla { a, ..color }));
    let series = |a: f32| SERIES.map(|color| over(rgb(color).into(), a));
    json!({
        "schema_version": 2,
        "id": "roundhouse",
        "name": "Roundhouse",
        "default_appearance": "dark",
        "form": {
            "density": "balanced", "radius": 6, "container_radius": 8, "stroke_width": 1, "connector_width": 1.25,
            "edge_style": "curved", "marker_style": "filled", "edge_label_bg": "canvas", "elevation": "flat",
            "chart": { "gridlines": true, "bar_radius": 4, "line_markers": true, "pie_gap_px": 2, "pie_opacity": 1.0 },
        },
        "appearances": { "dark": {
            "seed": {
                "canvas": hex(colors.pane), "surface": hex(colors.raised), "ink": hex(colors.text),
                "accent": hex(colors.brand), "callout": over(colors.prompt, colors.prompt.a),
                "success": hex(colors.done), "warn": hex(colors.warning), "danger": hex(colors.error),
                "info": hex(colors.link),
            },
            "roles": {
                "surface.node": hex(colors.raised), "surface.container": hex(colors.inset),
                "stroke.border": hex(colors.control_edge), "stroke.connector": hex(colors.text_muted),
                "stroke.guide": hex(colors.edge), "text.primary": hex(colors.text),
                "text.muted": hex(colors.text_muted), "text.title": hex(colors.text), "text.callout": hex(colors.text),
            },
            "data": { "ink": series(1.0), "fill": series(TINT), "fill_ink": hex(colors.text) },
        } },
        "overrides": [
            { "families": ["xychart"], "form": { "chart": { "bar_wireframe": true } } },
            { "families": ["sankey"], "data": { "fill": series(1.0) } },
            { "families": ["pie"], "data": { "fill": series(0.62) } },
            { "families": ["quadrantChart"], "data": { "ink": vec![hex(colors.brand); 4] } },
            { "families": ["gantt"], "data": { "fill": vec![hex(colors.raised); 4] },
              "roles": { "status.info": over(colors.brand, 0.5), "status.danger": over(colors.error, 0.5) } },
            { "families": ["gitGraph"], "form": { "connector_width": 3 },
              "roles": { "surface.node": hex(colors.pane) } },
            { "families": ["sequence"],
              "roles": { "stroke.guide": hex(colors.pane.blend(look::Strength::XStrong.of(colors.text_faint))) } },
            { "families": ["journey"], "roles": { "stroke.guide": hex(colors.text_faint) } },
            { "families": ["treeView"],
              "roles": { "surface.node": hex(colors.pane), "stroke.guide": hex(colors.text_faint) } },
            { "families": ["treemap"], "typography": { "base_size_px": 18 } },
        ],
    })
}

fn for_json(colors: &look::Colors) -> Value {
    json!({
        "mainBkg": look::hex(colors.raised), "clusterBkg": look::hex(colors.inset),
        "nodeBorder": look::hex(colors.control_edge), "textColor": look::hex(colors.text),
        "lineColor": look::hex(colors.text_muted),
    })
}
