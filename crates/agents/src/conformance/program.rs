use std::path::Path;

pub fn quoted(path: &Path) -> String {
    format!("'{}'", path.display().to_string().replace('\'', r"'\''"))
}

/// The adapter's process becomes the real CLI. Only the scripted model is reachable, and only the
/// CLI (including Codex's helpers) is readable in the person's home.
#[cfg(unix)]
pub(crate) fn sandboxed(
    room: &Path,
    cli: &Path,
    home: Option<&Path>,
    port: &str,
    package: Option<&Path>,
    arguments: &str,
) -> std::io::Result<std::path::PathBuf> {
    if !cfg!(target_os = "macos") {
        return Err(std::io::Error::other("scripted trials need macOS's sandbox-exec"));
    }
    let home = home.ok_or_else(|| std::io::Error::other("scripted trials need a home to exclude"))?.canonicalize()?;
    let cli = cli.canonicalize()?;
    let allowed = match package {
        // A standalone Codex in ~/bin mustn't grant read access to the entire home.
        Some(dir) if !home.starts_with(dir) => format!("(subpath {})", serde_json::to_string(dir)?),
        _ => format!("(literal {})", serde_json::to_string(&cli)?),
    };
    let home = serde_json::to_string(&home)?;
    let scratch = serde_json::to_string(&room.canonicalize()?)?;
    let profile = room.join("sandbox.sb");
    std::fs::write(
        &profile,
        format!(
            "(version 1)
(allow default)
(deny network-outbound)
(allow network-outbound (remote ip \"localhost:{port}\"))
(deny network-bind (local unix-socket))
(deny file-read* file-write* (subpath {home}))
(allow file-read* {allowed})
(allow file-read* file-write* (subpath {scratch}))
"
        ),
    )?;
    let body =
        format!("#!/bin/sh\nexec /usr/bin/sandbox-exec -f {} {} \"$@\"{arguments}\n", quoted(&profile), quoted(&cli));
    let bin = room.join("sandboxed-cli");
    process::testing::write_program(&bin, body)?;
    Ok(bin)
}

#[cfg(all(test, target_os = "macos"))]
#[test]
fn a_cli_can_read_its_scratch_project_but_cannot_read_the_rest_of_the_home() {
    let home = tempfile::tempdir().unwrap();
    let room = tempfile::tempdir_in(home.path()).unwrap();
    let project = room.path().join("README.md");
    let private = home.path().join("private");
    std::fs::write(&project, "project").unwrap();
    std::fs::write(&private, "private").unwrap();
    let home = home.path().canonicalize().unwrap();
    let bin = sandboxed(room.path(), Path::new("/bin/cat"), Some(&home), "1", Some(&home), "").unwrap();

    let result = process::testing::WholeEnvironment::for_a_test(room.path())
        .command(bin)
        .current_dir(room.path())
        .arg(project)
        .arg(private)
        .output()
        .unwrap();

    assert_eq!(result.stdout, b"project");
    assert!(!result.status.success());
}
