use std::borrow::Cow;
use std::panic::AssertUnwindSafe;
use std::time::Duration;

use merman::model::SemanticDiagramModel;
use merman::model::families::radar::RadarDiagramModel;
use merman::model::families::xy_chart::{XyChartAxisModel, XyChartDiagramModel, XyChartPlotType};
use merman::svg::{DiagramFamilyId, ScopedCssPostprocessor, SvgPipeline};
use merman::theme::{Appearance, ThemeCompiler, ThemeSelection};
use merman::{MermaidEngine, OperationControl, RenderOutput, RenderRequest, Renderer, SemanticArtifact, SvgRequest};
use serde_json::json;

use super::palette::TINT;
use super::{NotDrawn, Palette, measuring, tints};

/// How long a diagram may take to lay out, after which it's drawn as its code. A large one, of 500 boxes, takes a tenth
/// of this.
pub(super) const DEADLINE: Duration = Duration::from_secs(2);

/// Far more than a diagram anyone could read, so the time a text the agent got wrong can take is bounded before it's
/// started.
const LONGEST: usize = 64 * 1024;

/// Why not, if it can't be drawn. Slow, so it's for another thread.
pub(crate) fn svg(text: &str, palette: &Palette) -> Result<Vec<u8>, NotDrawn> {
    if text.len() > LONGEST {
        return Err(NotDrawn::TooLong);
    }
    let fonts = measuring::fonts().ok_or(NotDrawn::Unsaid)?;
    let theme = palette.theme(&fonts.family).to_string();
    let theme = ThemeCompiler::new().compile_json(theme.as_bytes(), Some(Appearance::Dark));
    let theme = theme.map_err(|_| NotDrawn::Unsaid)?;
    // It's not known to panic, but a picture isn't worth the app. Nothing it panics on is used after. Rust's default
    // hook still says so on stderr.
    let drawing = AssertUnwindSafe(|| {
        let parsed =
            Renderer::new().parse_semantic(text, OperationControl::new().with_deadline(DEADLINE)).ok().flatten();
        let family = parsed.as_ref().and_then(SemanticArtifact::family_id);
        // Merman's themes turn JSON and YAML white.
        let themed = family != Some(DiagramFamilyId::JSON);
        let model = parsed.as_ref().map(SemanticArtifact::model);
        let (text, orientation) = match model {
            Some(SemanticDiagramModel::XyChart(chart)) => (from_zero(text, chart), orientation(chart, fonts)),
            _ => (Cow::Borrowed(text), "vertical"),
        };
        // A text with a mistake isn't changed, so where Merman finds the mistake is where it is.
        let text = match family {
            Some(family) => tints::tinted(&text, family, palette.pane).into(),
            None => text,
        };
        let beside_radar = match model {
            Some(SemanticDiagramModel::Radar(radar)) => beside(radar, fonts),
            _ => 0.0,
        };
        let mut request = SvgRequest {
            pipeline: Some(pipeline()),
            environment: measuring::environment(fonts),
            ..SvgRequest::default()
        };
        if themed {
            request = request.with_native_theme(ThemeSelection::compiled(theme));
        }
        let config = merman::SourcePresentationConfig::from_value(config(palette, fonts, orientation, beside_radar));
        let renderer = Renderer::new().with_presentation_engine(MermaidEngine::new().with_site_config(config));
        renderer.render(RenderRequest::svg(&text, OperationControl::new().with_deadline(DEADLINE), request))
    });
    match std::panic::catch_unwind(drawing) {
        Ok(Ok(RenderOutput::Svg(Some(svg)))) => Ok(svg.svg().as_bytes().to_vec()),
        Ok(Err(error)) => Err(NotDrawn::of(&error, text)),
        Ok(Ok(_)) | Err(_) => Err(NotDrawn::Unsaid),
    }
}

fn config(palette: &Palette, fonts: &measuring::Fonts, orientation: &str, beside_radar: f64) -> serde_json::Value {
    json!({
        "darkMode": true,
        // The default look puts a shadow under some boxes, and its filter turns the app's dark greys green.
        "look": "classic",
        "fontFamily": fonts.family,
        "fontSize": "14px",
        "htmlLabels": false,
        "flowchart": { "htmlLabels": false },
        "themeVariables": palette.json(),
        "xyChart": {
            "height": 400,
            "chartOrientation": orientation,
            // Merman draws the axis below zero, so bars would stand clear of it. They stand on the gridline at zero.
            "xAxis": { "showAxisLine": false, "showTick": false },
            "yAxis": { "showAxisLine": false, "showTick": false },
        },
        // One colour for every flow, since one that fades between two ends' colours is muddy halfway.
        "sankey": { "linkColor": look::hex(palette.flow), "labelStyle": "outlined", "width": 780, "height": 380 },
        "packet": { "bitWidth": 22 },
        // At Merman's usual 8, a long name nearly touches a database's sides.
        "block": { "padding": 16 },
        "radar": { "width": 420, "height": 420, "marginLeft": beside_radar, "marginRight": beside_radar },
        // A diagram can't pick its own layout, since one that names a layout merman isn't built with, such as
        // `elk`, isn't drawn at all.
        "secure": ["layout"],
    })
}

/// With what Merman's theme can't say.
fn pipeline() -> SvgPipeline {
    let styles = [
        // Mermaid makes the ground behind the words on a line half see-through, so the line shows through them.
        (DiagramFamilyId::FLOWCHART, ".edgeLabel rect { opacity: 1 !important; }".into()),
        // Merman gives a block's words its edge too, and centres a database's on the whole of it, lid included. A
        // small one's lid is 14 px tall, so half of that puts them in the middle of the rest.
        (
            DiagramFamilyId::BLOCK,
            "tspan { stroke: none; } .outer-path + .label tspan.row { baseline-shift: -7px; }".into(),
        ),
        (DiagramFamilyId::XY_CHART, format!("[fill-opacity] {{ fill-opacity: {TINT}; stroke-width: 1px; }}")),
    ];
    styles.into_iter().fold(SvgPipeline::resvg_safe(), |pipeline, (family, css): (_, String)| {
        pipeline.with_family_postprocessor(family, ScopedCssPostprocessor::new(css))
    })
}

/// The room a radar chart's names need on either side of it. Merman leaves the same however long they are, and cuts
/// off the rest.
fn beside(radar: &RadarDiagramModel, fonts: &measuring::Fonts) -> f64 {
    widest(radar.axes.iter().map(|axis| axis.label.as_str()), fonts) + 20.0
}

/// Unless the text gives a range, Mermaid's axis runs from a chart's least value to its greatest, so its shortest bar
/// has no height and the rest mislead.
fn from_zero<'a>(text: &'a str, chart: &XyChartDiagramModel) -> Cow<'a, str> {
    let XyChartAxisModel::Linear { title, min: Some(min), max: Some(max) } = &chart.y_axis else { return text.into() };
    let bars = chart.plots.iter().any(|plot| plot.plot_type == XyChartPlotType::Bar);
    let given = text.lines().any(|line| line.trim_start().starts_with("y-axis") && line.contains("-->"));
    let (from, to) = (min.min(0.0), max.max(0.0));
    if !bars || given || (from, to) == (*min, *max) {
        return text.into();
    }
    let title = if title.is_empty() { String::new() } else { format!("\"{}\" ", title.replace('"', "")) };
    format!("{text}\ny-axis {title}{from} --> {to}\n").into()
}

/// How much of a chart's width is its names'.
const NAMES: f64 = 600.0;

/// On its side when the names under it wouldn't fit side by side, since beside it each has a line to itself.
fn orientation(chart: &XyChartDiagramModel, fonts: &measuring::Fonts) -> &'static str {
    let XyChartAxisModel::Band { categories, .. } = &chart.x_axis else { return "vertical" };
    #[expect(clippy::cast_precision_loss, reason = "a chart has far fewer names than 2^52")]
    let across = (widest(categories.iter().map(String::as_str), fonts) + 4.0) * categories.len() as f64;
    if across > NAMES { "horizontal" } else { "vertical" }
}

fn widest<'a>(names: impl Iterator<Item = &'a str>, fonts: &measuring::Fonts) -> f64 {
    let style = merman::svg::TextStyle { font_size: 14.0, ..merman::svg::TextStyle::default() };
    names.map(|name| fonts.width(name, &style)).fold(0.0, f64::max)
}
