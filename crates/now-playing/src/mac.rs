use std::io::Write as _;
use std::os::unix::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

/// A Mac pauses through a private framework, so it can fail as Apple changes the Mac, and then pauses nothing.
pub const PAUSES: bool = true;

/// Holds a pause whether or not anything was playing to pause.
pub struct Paused(Child);

impl Paused {
    /// Perl exits early when there was nothing to pause. Waiting for the headphones then could keep a
    /// later recording from pausing something that has started playing since.
    pub fn ended(&mut self) -> bool {
        matches!(self.0.try_wait(), Ok(Some(_)))
    }
}

const FUNCTION: &str = "roundhouse_pause_while_held";

const LOAD: &str = "use DynaLoader; my ($library, $function) = @ARGV; \
    my $handle = DynaLoader::dl_load_file($library, 0) or die DynaLoader::dl_error(); \
    my $symbol = DynaLoader::dl_find_symbol($handle, $function) or die DynaLoader::dl_error(); \
    DynaLoader::dl_install_xsub('main::pause', $symbol); pause();";

/// Doesn't wait for perl. `None` where there's no library, or perl didn't start. Perl's own failures, such as once
/// Apple stops it loading the library, end it, which pauses nothing.
pub fn pause() -> Option<Paused> {
    Command::new("/usr/bin/perl")
        .arg("-e")
        .arg(LOAD)
        .arg(library(&std::env::current_exe().ok()?, Path::is_file)?)
        .arg(FUNCTION)
        // Nothing in the app's environment, such as `PERL5OPT`, changes what perl does.
        .env_clear()
        // Written to by `play_again`, and closed once the app ends, however it ends.
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        // So Control-C in the terminal that ran the app doesn't end it too, before it plays again.
        .process_group(0)
        .spawn()
        .ok()
        .map(Paused)
}

/// Waits until perl has played again, or has ended.
pub fn play_again(Paused(mut perl): Paused) {
    if let Some(mut input) = perl.stdin.take() {
        // A byte says to, as the end of the input does. The end alone could be held up: std on a Mac makes the pipe
        // before marking it to close as other programs start, so one another thread starts at that moment would keep
        // it open. Fails where perl has ended already, having paused nothing.
        let _ = input.write_all(b"\n");
    }
    // Every wait in the library has a limit, once it has its byte, so this returns.
    let _ = perl.wait();
}

fn library(program: &Path, is_file: impl Fn(&Path) -> bool) -> Option<PathBuf> {
    let built = Path::new(env!("ROUNDHOUSE_NOW_PLAYING"));
    let packaged = program.with_file_name(built.file_name()?);
    if is_file(&packaged) {
        return Some(packaged);
    }

    // Cargo runs binaries from the profile folder, examples from examples/ and tests from
    // build/<crate>/<hash>/out/ with content fingerprints, or deps/ without them.
    let dir = program.parent()?;
    let profile = if dir.ends_with("examples") || dir.ends_with("deps") {
        dir.parent()?
    } else if dir.ends_with("out")
        && let Some(build) = dir.ancestors().nth(3).filter(|p| p.ends_with("build"))
    {
        build.parent()?
    } else {
        dir
    };
    let local = profile.join(built);
    is_file(&local).then_some(local)
}

#[cfg(test)]
mod tests {
    use std::ffi::{CString, c_char, c_int, c_void};
    use std::os::unix::ffi::OsStrExt as _;
    use std::path::Path;

    use super::{FUNCTION, library};

    #[test]
    fn each_checkout_loads_its_own_build_and_a_package_prefers_its_copy() {
        let profile = Path::new("/another checkout/target/debug");
        let local = profile.join(env!("ROUNDHOUSE_NOW_PLAYING"));
        assert!(local.starts_with(profile.join("build")));
        for exe in ["roundhouse-desktop", "examples/look", "build/desktop/abcd/out/ui", "deps/ui"] {
            let found = library(&profile.join(exe), |path| path == local);
            assert_eq!(found.as_deref(), Some(local.as_path()), "{exe}");
        }

        let program = profile.join("roundhouse-desktop");
        let packaged = profile.join("libroundhouse_now_playing.dylib");
        assert_eq!(library(&program, |_| true), Some(packaged));
        assert_eq!(library(&program, |_| false), None);
    }

    unsafe extern "C" {
        fn dlopen(path: *const c_char, mode: c_int) -> *mut c_void;
        fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
    }

    /// Finds the function without calling it, since calling it would pause whatever plays on the machine running the
    /// test.
    #[test]
    fn the_build_makes_the_library_with_the_function_perl_calls() {
        let path = library(&std::env::current_exe().unwrap(), Path::is_file).unwrap();
        let library = CString::new(path.as_os_str().as_bytes()).unwrap();
        let function = CString::new(FUNCTION).unwrap();

        // SAFETY: a C string naming the library the build script made from this crate, which runs nothing as it loads
        // but the standard library's own setup.
        let handle = unsafe { dlopen(library.as_ptr(), 1) };
        assert!(!handle.is_null(), "{library:?} doesn't load");
        // SAFETY: a handle `dlopen` gave, and a C string.
        let symbol = unsafe { dlsym(handle, function.as_ptr()) };

        assert!(!symbol.is_null(), "{library:?} has no {FUNCTION}");
    }
}
