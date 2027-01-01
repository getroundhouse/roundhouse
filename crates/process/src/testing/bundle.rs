//! A Mac ends a program run from a bundle that isn't sealed as that bundle's, and tells whoever is at its screen that
//! the bundle is damaged. So a test's bundle is sealed, with a signature of no identity, which is enough for a Mac to
//! run one made on it.

use std::path::Path;
use std::{fs, io};

use super::install_program;

/// Makes the bundle at `bundle`, sealed, with a copy of the program at `source` as its program, at `program`, which can
/// be run once this returns, as [`install_program`] says. On any other system it's only a folder with the program in
/// it.
pub fn install_bundle(source: &Path, bundle: &Path, program: &Path) -> io::Result<()> {
    let name = program.file_name().and_then(|name| name.to_str());
    let name = name.ok_or_else(|| io::Error::other(format!("{} has no name", program.display())))?;
    if let Some(dir) = program.parent() {
        fs::create_dir_all(dir)?;
    }
    install_program(source, program)?;
    let contents = bundle.join("Contents");
    fs::write(contents.join("Info.plist"), info(name))?;
    // As a release's bundle holds its icon. The seal covers it, so a copy that left it out wouldn't be sealed.
    fs::create_dir_all(contents.join("Resources"))?;
    fs::write(contents.join("Resources").join("AppIcon.icns"), "an icon")?;
    seal(bundle)
}

/// Install and sign a helper before [`install_bundle`] seals the bundle that contains it.
pub fn install_bundle_helper(source: &Path, helper: &Path) -> io::Result<()> {
    if let Some(dir) = helper.parent() {
        fs::create_dir_all(dir)?;
    }
    install_program(source, helper)?;
    seal(helper)
}

/// The identifier is no bundle's that ships, so nothing a Mac records of a test's bundle is put down to one.
fn info(program: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>CFBundleExecutable</key>
	<string>{program}</string>
	<key>CFBundleIdentifier</key>
	<string>dev.getroundhouse.tests.stand-in</string>
	<key>CFBundlePackageType</key>
	<string>APPL</string>
</dict>
</plist>
"#
    )
}

/// Replaces any signature the program came with, which was only for the program.
#[cfg(target_os = "macos")]
fn seal(bundle: &Path) -> io::Result<()> {
    let signed = std::process::Command::new("codesign").args(["--force", "--sign", "-"]).arg(bundle).output()?;
    if signed.status.success() {
        return Ok(());
    }
    let said = String::from_utf8_lossy(&signed.stderr);
    Err(io::Error::other(format!("codesign couldn't seal {}: {}", bundle.display(), said.trim())))
}

#[cfg(not(target_os = "macos"))]
#[expect(clippy::unnecessary_wraps, reason = "it takes the place of a Mac's `seal`, which can fail")]
fn seal(_bundle: &Path) -> io::Result<()> {
    Ok(())
}
