//! The board checker runs on every platform, but only a Mac can build the scene renderer. Read just the
//! names from the scene declarations. A Mac test checks the result against the renderer's catalog.

use std::error::Error;
use std::path::Path;
use std::{env, fs};

use syn::{Expr, Item, Lit, Member, Type};

fn main() -> Result<(), Box<dyn Error>> {
    let desktop = Path::new("../desktop-scenes/src");
    let mobile = Path::new("../mobile-scenes/src");
    let mut names = Vec::new();
    for (folder, prefix) in
        [(desktop.join("gallery"), ""), (desktop.join("gallery/boards"), ""), (mobile.join("phone"), "phone/")]
    {
        println!("cargo::rerun-if-changed={}", folder.display());
        for file in fs::read_dir(folder)? {
            let path = file?.path();
            if path.extension().is_some_and(|ext| ext == "rs") {
                read(&path, prefix, &mut names)?;
            }
        }
    }
    let settings = desktop.join("settings.rs");
    println!("cargo::rerun-if-changed={}", settings.display());
    read(&settings, "", &mut names)?;
    names.sort_unstable();
    let out = env::var_os("OUT_DIR").ok_or("no build directory")?;
    fs::write(Path::new(&out).join("scenes.txt"), names.join("\n"))?;
    Ok(())
}

fn read(file: &Path, prefix: &str, names: &mut Vec<String>) -> Result<(), Box<dyn Error>> {
    let source = fs::read_to_string(file)?;
    for item in syn::parse_file(&source)?.items {
        let Item::Const(list) = item else { continue };
        let Type::Reference(reference) = list.ty.as_ref() else { continue };
        let Type::Slice(slice) = reference.elem.as_ref() else { continue };
        let screens = matches!(slice.elem.as_ref(), Type::Path(ty) if ty.path.is_ident("Screen"));
        if !screens && list.ident != "PAGES" {
            continue;
        }
        let Expr::Reference(reference) = *list.expr else { continue };
        let Expr::Array(array) = *reference.expr else { continue };
        for entry in array.elems {
            let name = name_of(&entry).ok_or_else(|| format!("missing scene name in {}", file.display()))?;
            names.push(format!("{prefix}{name}"));
        }
    }
    Ok(())
}

/// A screen's name field, the first argument of a helper, or the first item of a Settings page pair.
fn name_of(entry: &Expr) -> Option<String> {
    let value = match entry {
        Expr::Struct(screen) => {
            &screen.fields.iter().find(|f| matches!(&f.member, Member::Named(id) if id == "name"))?.expr
        }
        Expr::Call(helper) => helper.args.first()?,
        Expr::Tuple(page) => page.elems.first()?,
        _ => return None,
    };
    let Expr::Lit(literal) = value else { return None };
    let Lit::Str(name) = &literal.lit else { return None };
    Some(name.value())
}
