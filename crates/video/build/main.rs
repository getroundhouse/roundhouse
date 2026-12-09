//! Compiles libvpx's decoders from the source it fetches, with the config `tools/libvpx-sync.sh` wrote for the target,
//! into one static library. On x86 nasm has to be on the PATH, since libvpx's plain C can't keep up with a 60 fps
//! Retina recording on an older core.

use std::collections::BTreeMap;
use std::env;
use std::error::Error;
use std::path::{MAIN_SEPARATOR, Path, PathBuf};
use std::process::Command;

use libvpx_build::{Compiler, Config, flags, sources};

mod fetch;

fn main() -> Result<(), Box<dyn Error>> {
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR")?);
    let libvpx = manifest.join("../../third_party/libvpx");
    println!("cargo::rerun-if-changed={}", libvpx.display());
    let config = Config::for_target(&env::var("CARGO_CFG_TARGET_ARCH")?, &env::var("CARGO_CFG_TARGET_OS")?)?;
    let compiler = compiler()?;
    let configured = libvpx.join("config").join(config.folder());
    let out = PathBuf::from(env::var("OUT_DIR")?);
    let source = fetch::source(std::fs::read_to_string(libvpx.join("COMMIT"))?.trim(), &out)?;
    let list = std::fs::read_to_string(configured.join("sources.txt"))?;
    let files = sources(&list);

    // Every file in one group takes the same flags, since a `cc::Build` gives its flags to all its files.
    let mut groups: BTreeMap<&[&str], Vec<PathBuf>> = BTreeMap::new();
    for file in &files.c {
        groups.entry(flags(file, compiler)).or_default().push(source.join(file));
    }
    groups.entry(&[]).or_default().push(configured.join("vpx_config.c"));
    let mut objects = Vec::new();
    for (flags, files) in groups {
        let mut build = c_build(&libvpx, &configured, &source);
        for flag in flags {
            build.flag(flag);
        }
        objects.extend(build.files(files).try_compile_intermediates()?);
    }
    if let Some(format) = config.assembly_format() {
        let assembled = out.join("assembly");
        std::fs::create_dir_all(&assembled)?;
        for file in &files.assembly {
            objects.push(assemble(&source, &configured, file, format, &assembled)?);
        }
    }
    cc::Build::new().objects(objects).try_compile("vpx")?;
    Ok(())
}

/// clang-cl takes MSVC's flags, but for libvpx's extensions.
fn compiler() -> Result<Compiler, cc::Error> {
    let found = cc::Build::new().try_get_compiler()?;
    Ok(if found.is_like_clang_cl() {
        Compiler::ClangCl
    } else if found.is_like_msvc() {
        Compiler::Msvc
    } else {
        Compiler::Gnu
    })
}

/// Finds the config's headers before the source's. Optimized and without libvpx's own checks whatever the profile, so
/// a debug build of the app plays video as a release does.
fn c_build(libvpx: &Path, configured: &Path, source: &Path) -> cc::Build {
    let mut build = cc::Build::new();
    build
        .include(configured)
        .include(libvpx.join("config"))
        .include(source)
        .opt_level(3)
        .debug(false)
        .define("NDEBUG", None)
        .warnings(false);
    build
}

fn assemble(source: &Path, configured: &Path, file: &str, format: &str, out: &Path) -> Result<PathBuf, Box<dyn Error>> {
    let object = out.join(format!("{}.o", file.replace('/', "_")));
    // nasm adds a file it includes to `-I` as it's written, so each folder ends with a separator.
    let include = |dir: &Path| format!("-I{}{MAIN_SEPARATOR}", dir.display());
    let assembled = Command::new("nasm")
        .args(["-f", format])
        .arg(include(configured))
        .arg(include(source))
        .arg("-o")
        .arg(&object)
        .arg(source.join(file))
        .status()
        .map_err(|error| {
            format!(
                "couldn't run nasm, which building libvpx for x86 needs, as docs/reference/commands.md says: {error}"
            )
        })?;
    if !assembled.success() {
        return Err(format!("nasm couldn't assemble {file}: {assembled}").into());
    }
    Ok(object)
}
