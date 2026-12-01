use super::{PathBuf, Stack};

pub(crate) const LOGGED_IN_AS: &str = "ada";
pub(crate) const LOGGED_IN_WITH: &str = "gho_made_up_for_ada";

/// A `gh` that stands in for the real one, with an `ssh` beside it, which answers as GitHub does, so nothing an agent
/// or the hub asks `gh` or `ssh` leaves the machine.
pub(crate) struct StandInGh {
    bin: PathBuf,
}

impl StandInGh {
    /// Replaces the stack's hub with one that uses it.
    pub(crate) fn start(stack: &mut Stack) -> Self {
        stack.kill_hub();
        let gh = Self { bin: stack.path("bin") };
        std::fs::create_dir_all(&gh.bin).unwrap();
        process::testing::write_program(&gh.bin.join("gh"), Self::script()).unwrap();
        process::testing::write_program(&gh.bin.join("ssh"), Self::ssh_script()).unwrap();
        // Workers get the hub's PATH, since the stack's hubs have no login shell to ask for one.
        stack.env.put_first_on_path(&gh.bin);
        stack.start_hub();
        gh
    }

    fn ssh_script() -> String {
        format!(
            "#!/bin/sh\necho \"Hi {LOGGED_IN_AS}! You've successfully authenticated, but GitHub does not provide shell \
             access.\" >&2\nexit 1\n"
        )
    }

    fn script() -> String {
        format!(
            r#"#!/bin/sh
[ "$1 $2" = 'auth status' ] && exec echo '{{"hosts":{{"github.com":[{{"state":"success","active":true,"login":"{LOGGED_IN_AS}"}}]}}}}'
[ "$1 $2" = 'auth token' ] && exec echo '{LOGGED_IN_WITH}'
exit 1
"#
        )
    }
}
