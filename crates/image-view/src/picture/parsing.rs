//! GPUI draws an SVG with `usvg`'s default options, which read any file an `<image>` in it names, and read on and on
//! from one such as `/dev/zero`. So each drawing is read here first, with any image it names by a path or an address
//! left out, and written out again as the SVG GPUI draws. The file tab and the diff draw the worktree's SVGs with it
//! too.

use std::sync::{Arc, LazyLock};

use usvg::{ImageHrefResolver, Options, Tree, WriteOptions, fontdb};

use super::size::PixelSize;

/// An SVG as GPUI draws it, with the size it says it is, in pixels, which GPUI keeps to itself.
pub(super) struct SafeSvg {
    pub(super) svg: Vec<u8>,
    pub(super) size: PixelSize,
}

/// `None` if they aren't one, or it has no size. Slow, since its text is laid out with the machine's fonts, so it's for
/// another thread.
pub(super) fn safe(bytes: &[u8]) -> Option<SafeSvg> {
    sanitized(bytes, true)
}

/// An icon comes from another server. Only its own vector paths may contribute pixels.
pub(super) fn icon(bytes: &[u8]) -> Option<SafeSvg> {
    // Accept plain SVG only, so the cap on the advertised bytes applies to the document being parsed.
    std::str::from_utf8(bytes).ok()?;
    sanitized(bytes, false)
}

fn sanitized(bytes: &[u8], embedded_images: bool) -> Option<SafeSvg> {
    let resolver = ImageHrefResolver {
        resolve_data: if embedded_images {
            ImageHrefResolver::default_data_resolver()
        } else {
            Box::new(|_, _, _| None)
        },
        // Anything but a `data:` address, such as a path, isn't read.
        resolve_string: Box::new(|_, _| None),
    };
    let options = Options { image_href_resolver: resolver, fontdb: system_fonts(), ..Options::default() };
    let tree = Tree::from_data(bytes, &options).ok()?;
    if !embedded_images && tree.root().children().is_empty() {
        return None;
    }
    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a side of a drawing, in whole pixels")]
    let whole = |side: f32| Some(side.ceil() as u32).filter(|side| *side > 0);
    let size = PixelSize::new(whole(tree.size().width())?, whole(tree.size().height())?);
    // Its words as words, since GPUI lays them out again with the fonts it has.
    let written = tree.to_string(&WriteOptions { preserve_text: true, ..WriteOptions::default() });
    Some(SafeSvg { svg: written.into_bytes(), size })
}

/// The system's fonts, which a drawing's words are laid out with, as GPUI lays them out.
pub fn system_fonts() -> Arc<fontdb::Database> {
    static FONTS: LazyLock<Arc<fontdb::Database>> = LazyLock::new(|| {
        let mut fonts = fontdb::Database::new();
        fonts.load_system_fonts();
        Arc::new(fonts)
    });
    FONTS.clone()
}

#[cfg(test)]
mod tests {
    use super::{PixelSize, safe};

    #[test]
    fn a_drawing_shows_no_file_it_names_by_its_path() {
        let dir = tempfile::tempdir().unwrap();
        let elsewhere = dir.path().join("elsewhere.png");
        // A red pixel, as a PNG.
        let pixel = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGP4z8DwHwAFAAH/iZk9HQAAAABJRU5ErkJggg==";
        image::RgbaImage::new(1, 1).save(&elsewhere).unwrap();
        let held = format!("data:image/png;base64,{pixel}");
        let drawing = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="60" height="30">
                 <image href="{}" width="30" height="30"/>
                 <image href="{held}" x="30" width="30" height="30"/>
               </svg>"#,
            elsewhere.display()
        );

        let safe = safe(drawing.as_bytes()).expect("a drawing");

        let written = String::from_utf8(safe.svg).unwrap();
        assert_eq!(written.matches("<image").count(), 1, "only the one it holds: {written}");
        assert!(!written.contains("elsewhere"), "{written}");
        assert_eq!(safe.size, PixelSize::new(60, 30), "the size it says");
    }

    #[test]
    fn what_isnt_a_drawing_is_none() {
        assert!(safe(b"not a drawing").is_none());
        assert!(safe(br#"<svg xmlns="http://www.w3.org/2000/svg" width="0" height="10"/>"#).is_none(), "no size");
    }
}
