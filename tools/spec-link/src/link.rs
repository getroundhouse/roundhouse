use std::path::{Path, PathBuf};

use proc_macro2::{Literal, TokenStream};
use spec_index::Link;

use crate::rules;

/// `item` unchanged, with what has the build read the rule's file, so it's built again when the file changes. Or
/// `item` with the error, so the test still compiles and only the attribute is marked.
pub(crate) fn expand(args: TokenStream, mut item: TokenStream) -> TokenStream {
    item.extend(checked(args).unwrap_or_else(|error| error.to_compile_error()));
    item
}

fn checked(args: TokenStream) -> syn::Result<TokenStream> {
    let Link { file, rule, .. } = syn::parse2(args)?;
    let spec = spec_folder().map_err(|message| syn::Error::new(file.span(), message))?;
    let path = spec.join(file.value());
    let slugs = rules::slugs(&path, &file.value()).map_err(|message| syn::Error::new(file.span(), message))?;
    rules::find(&slugs, &rule.value()).map_err(|message| syn::Error::new(rule.span(), message))?;
    let path = path.to_str().ok_or_else(|| syn::Error::new(file.span(), "the spec's path isn't UTF-8"))?;
    // A literal of the path, escaped, as a path on Windows has to be.
    let read = format!("const _: &str = ::core::include_str!({});", Literal::string(path));
    read.parse().map_err(|error| syn::Error::new(file.span(), error))
}

/// `docs/spec/` in the checkout that holds the crate being built, which Cargo names to the compiler that runs this.
fn spec_folder() -> Result<PathBuf, String> {
    let crate_folder = std::env::var_os("CARGO_MANIFEST_DIR").ok_or("Cargo didn't say which crate it's building")?;
    Path::new(&crate_folder)
        .ancestors()
        .map(|folder| folder.join("docs/spec"))
        .find(|spec| spec.is_dir())
        .ok_or_else(|| "no docs/spec/ above the crate".to_string())
}
