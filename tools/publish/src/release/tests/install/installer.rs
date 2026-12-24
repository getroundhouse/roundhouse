//! A machine for `site/hub/install.sh` to install a hub on: stand-ins for `sudo`, `id` and `uname` first on its PATH,
//! a folder for what it downloads, and the bench's bucket, served over HTTP, to download from. The script runs as
//! `curl … | sh` runs it, read from its stdin, and in a session with no terminal.

use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use distributions::Target;
use fetching::serving::Server;
use process::Detached;
use process::testing::write_program;
use update_feed::Channel;

use super::script::{published, script};
use crate::release::candidate::SourceFeed;
use crate::release::tests::bench::{Bench, SPEAKS, floors};
use crate::release::{Run, channel};
use crate::signed::write;

/// Stands in for the daemon's role that starts a program in a new session, which has no terminal.
const STARTER: &str = env!("CARGO_BIN_FILE_SESSION_STARTER_session_starter");

/// What a stand-in for a hub's `roundhouse` says before what it was run with.
pub(super) const RAN: &str = "ran: ";
pub(super) const NO_TERMINAL: &str = "with no terminal to open";

/// A hub's archive holding `files`, each a program.
pub(super) fn archive(files: &[(&str, &str)]) -> Vec<u8> {
    let dir = tempfile::tempdir().unwrap();
    let (holding, packed) = (dir.path().join("hub"), dir.path().join("hub.tar.gz"));
    for (name, content) in files {
        let program = holding.join(name);
        fs::create_dir_all(program.parent().unwrap()).unwrap();
        write_program(&program, content).unwrap();
    }
    let names = files.iter().map(|(name, _)| name);
    let made = Command::new("tar").arg("-czf").arg(&packed).arg("-C").arg(&holding).args(names).status().unwrap();
    assert!(made.success(), "tar ended with {made}");
    fs::read(&packed).unwrap()
}

/// The archive of a hub whose `roundhouse` says `says`, what it was run with, and that it had no terminal to open,
/// where it had none. Where a test names a file in `WAITS`, it makes that and waits to be stopped, as an install still
/// at work.
pub(super) fn hub(target: Target, version: &str, says: &str) -> Vec<u8> {
    let roundhouse = [
        "#!/bin/sh".to_owned(),
        format!("echo \"{says} {RAN}$*\""),
        format!("(: < /dev/tty) 2> /dev/null || echo \"{NO_TERMINAL}\""),
        "[ -z \"${WAITS:-}\" ] || { : > \"$WAITS\"; exec sleep 30; }\n".to_owned(),
    ]
    .join("\n");
    let contents = target.plan(version).hub.unwrap().archive.contents;
    let files: Vec<_> = contents
        .programs
        .iter()
        .map(|program| {
            let content = if program.binary == "roundhouse" { roundhouse.as_str() } else { "#!/bin/sh\n" };
            (program.path.as_str(), content)
        })
        .collect();
    archive(&files)
}

/// One run of the release job, whose packaging makes an archive of the hub that unpacks.
pub(super) fn release(bench: &Bench, version: &str) {
    let unpacks = |run: &Run| {
        let made = hub(bench.target, version, &format!("the hub of {version}"));
        fs::write(run.releases().join(bench.hub_name(version)), made).unwrap();
    };
    bench.release_packed(&bench.bucket(), version, 10, &floors(SPEAKS, None), unpacks).unwrap();

    // The installer reads the promoted selection on Linux and the public archive on Mac.
    let plan = bench.target.app_on(version, Channel::Stable);
    let edge = SourceFeed::read(&bench.bucket(), bench.key(), bench.target, Channel::Edge).unwrap().unwrap();
    let manifest = fs::read(bench.in_bucket(&plan.manifest)).unwrap();
    let selected = channel::selection(&plan, &manifest, &edge.steps(version).unwrap(), Some(Channel::Edge)).unwrap();
    let feed = bench.in_bucket(&plan.current);
    write(&feed, &selected).unwrap();
    bench.sign_file(&feed);
    let hub = plan.hub.unwrap();
    fs::copy(bench.in_bucket(&hub.archive.key), bench.in_bucket(&hub.download)).unwrap();
}

/// What a run of the script came to: how it ended, which is nothing where a signal ended it, and what it wrote to
/// stdout and to stderr.
pub(super) struct Ran {
    pub(super) status: Option<i32>,
    pub(super) said: String,
    pub(super) errors: String,
}

pub(super) fn finished(running: Child) -> Ran {
    let output = running.wait_with_output().unwrap();
    let text = |written: &[u8]| String::from_utf8_lossy(written).into_owned();
    Ran { status: output.status.code(), said: text(&output.stdout), errors: text(&output.stderr) }
}

pub(super) struct Installer {
    pub(super) bench: Bench,
}

impl Installer {
    /// A Linux machine on amd64, with someone on it who isn't root and whose `sudo` runs what it's given, and the
    /// bucket `channel`'s releases publish to.
    pub(super) fn new(channel: &str) -> Self {
        let installer = Self { bench: Bench::new(Target::named(channel).unwrap()) };
        for dir in [installer.bin(), installer.tmp()] {
            fs::create_dir(dir).unwrap();
        }
        installer.stand_in("sudo", "echo \"sudo ran it\"\nexec \"$@\"");
        installer.machine("Linux", "x86_64");
        installer.user(501);
        installer
    }

    fn bin(&self) -> PathBuf {
        self.bench.dir().join("bin")
    }

    /// Where the script makes the folder it downloads to.
    fn tmp(&self) -> PathBuf {
        self.bench.dir().join("tmp")
    }

    /// What a run left of what it downloaded.
    pub(super) fn left(&self) -> Vec<PathBuf> {
        fs::read_dir(self.tmp()).unwrap().flatten().map(|entry| entry.path()).collect()
    }

    /// A program on the script's PATH, in place of the machine's.
    pub(super) fn stand_in(&self, name: &str, script: &str) {
        write_program(&self.bin().join(name), format!("#!/bin/sh\n{script}\n")).unwrap();
    }

    /// The file `uname` makes when it's asked, which is the first thing the script does.
    pub(super) fn asked(&self) -> PathBuf {
        self.bench.dir().join("asked")
    }

    /// What `uname` says this machine is.
    pub(super) fn machine(&self, system: &str, processor: &str) {
        let asked = self.asked();
        let says = format!("case $1 in -s) echo {system} ;; -m) echo {processor} ;; esac");
        self.stand_in("uname", &format!(": > \"{}\"\n{says}", asked.display()));
    }

    pub(super) fn user(&self, uid: u32) {
        self.stand_in("id", &format!("echo {uid}"));
    }

    /// The script as it's published, but for where it downloads from, which is `server`, and the key it trusts, which
    /// is the bench's.
    pub(super) fn script(&self, server: &Server) -> String {
        let key = STANDARD.encode(self.bench.key().0);
        let mut script = script();
        for (held, here) in [(published("url"), &server.base), (published("key"), &key)] {
            assert_eq!(script.matches(&held).count(), 1, "{held}");
            script = script.replace(&held, here);
        }
        script
    }

    /// Starts `script`, read from its stdin with `typed` after `sh -s --`, leading a session with no terminal, so a
    /// signal sent to its group reaches all it runs, as Ctrl-C does.
    pub(super) fn start(&self, script: &[u8], typed: &[&str], environment: &[(&str, &Path)]) -> Child {
        let piped = self.bench.dir().join("install.sh");
        fs::write(&piped, script).unwrap();
        let mut sh = Detached::new(Path::new(STARTER), Path::new("/bin/sh"));
        sh.command()
            .args(["-s", "--"])
            .args(typed)
            .stdin(File::open(&piped).unwrap())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .env_clear()
            .env("PATH", format!("{}:/usr/bin:/bin", self.bin().display()))
            .env("TMPDIR", self.tmp())
            .envs(environment.iter().copied());
        sh.spawn().unwrap()
    }

    /// One run of the script against the bucket as it is now.
    pub(super) fn run(&self, typed: &[&str]) -> Ran {
        let server = self.bench.serve();
        finished(self.start(self.script(&server).as_bytes(), typed, &[]))
    }

    pub(super) fn assert_refused(&self, why: &str) {
        let Ran { status, said, errors } = self.run(&[]);

        assert_ne!(status, Some(0), "{said}{errors}");
        assert!(errors.contains(why), "{errors:?} doesn't say {why:?}");
        assert!(!said.contains(RAN) && !errors.contains(RAN), "{said}{errors}");
        assert_eq!(self.left(), Vec::<PathBuf>::new());
    }
}
