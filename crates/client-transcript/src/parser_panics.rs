//! The `markdown` crate panics on some texts the agent can write, such as `"a\n===\n---\nb\n==="`, which would end the
//! app each time its chat was drawn. So everything here that parses Markdown goes through [`unless_it_panics`]. The
//! worker catches the panic itself, since nothing both crates depend on parses Markdown.

use std::panic::UnwindSafe;

/// `None` if it failed or panicked. Rust's default hook still says so on stderr each time.
pub(crate) fn unless_it_panics<T, E>(parse: impl FnOnce() -> Result<T, E> + UnwindSafe) -> Option<T> {
    std::panic::catch_unwind(parse).ok()?.ok()
}

#[cfg(test)]
mod tests {
    use crate::images_apart::images_apart;
    use crate::texts::{Leaf, leaves};

    #[test]
    fn a_text_the_parser_panics_on_is_read_as_it_is_written() {
        let panics = "a\n===\n---\nb\n===";
        let with_images = format!("![Before](before.png)\n![After](after.png)\n\n{panics}");

        let read = std::panic::catch_unwind(|| leaves(panics));
        let apart = std::panic::catch_unwind(|| images_apart(&with_images).into_owned());

        let read = read.unwrap_or_else(|_| panic!("the kit's parse panicked"));
        assert_eq!(read.iter().map(Leaf::shows).collect::<Vec<_>>(), [panics], "the kit's parse");
        let apart = apart.unwrap_or_else(|_| panic!("finding the images written one after another panicked"));
        assert_eq!(apart, with_images, "finding the images written one after another");
    }
}
