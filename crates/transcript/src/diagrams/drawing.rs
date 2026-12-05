use super::NotDrawn;
use super::Palette;
use super::measuring;
use merman::svg::SvgPipeline;
use merman::{OperationControl, RenderOutput, RenderRequest, Renderer, SvgRequest};
use std::panic::AssertUnwindSafe;
use std::time::Duration;

pub(crate) const LANGUAGE: &str = "mermaid";

/// How long a diagram may take to lay out, after which it's drawn as its code. A large one, of 500 boxes, takes a tenth
/// of this.
pub(super) const DEADLINE: Duration = Duration::from_secs(2);

/// Far more than a diagram anyone could read, so the time a text the agent got wrong can take is bounded before it's
/// started.
const LONGEST: usize = 64 * 1024;

/// Whether a code block in `language` is a diagram, as GitHub reads it.
pub(crate) fn is_diagram(language: Option<&str>) -> bool {
    language.is_some_and(|language| language.eq_ignore_ascii_case(LANGUAGE))
}

/// Why not, if it can't be drawn. Slow, so it's for another thread.
pub(crate) fn svg(text: &str, palette: &Palette) -> Result<Vec<u8>, NotDrawn> {
    if text.len() > LONGEST {
        return Err(NotDrawn::TooLong);
    }
    let fonts = measuring::fonts().ok_or(NotDrawn::Unsaid)?;
    let request = SvgRequest {
        pipeline: Some(SvgPipeline::resvg_safe()),
        environment: measuring::environment(fonts),
        ..SvgRequest::default()
    };
    let config = merman::SourcePresentationConfig::from_value(palette.config(&fonts.family));
    let renderer = Renderer::new().with_presentation_engine(merman::MermaidEngine::new().with_site_config(config));
    let control = OperationControl::new().with_deadline(DEADLINE);
    // It's not known to panic, but a picture isn't worth the app. Nothing it panics on is used after. Rust's default
    // hook still says so on stderr.
    let drawing = AssertUnwindSafe(|| renderer.render(RenderRequest::svg(text, control, request)));
    match std::panic::catch_unwind(drawing) {
        Ok(Ok(RenderOutput::Svg(Some(svg)))) => Ok(svg.svg().as_bytes().to_vec()),
        Ok(Err(error)) => Err(NotDrawn::of(&error, text)),
        Ok(Ok(_)) | Err(_) => Err(NotDrawn::Unsaid),
    }
}
