use std::ffi::OsStr;
use std::path::Path;

use process::Environment;

/// Has a plain `git push` of a branch with no upstream, as each branch Roundhouse makes starts, set the one it pushes
/// to, which is how the hub finds the branch's pull request. Git gives the environment's config precedence over the
/// person's, so this holds over their `false`. A push that names what it pushes, or pushes to an address, sets none.
const PUSH_SETS_UPSTREAM: (&str, &str) = ("push.autoSetupRemote", "true");

const COUNT: &str = "GIT_CONFIG_COUNT";

/// What git is given under the machine's login: the settings `machine` already gives git, which are the person's, then
/// the worker's.
pub(super) fn under_the_machines_login(machine: Environment) -> Environment {
    let first = inherited(&machine);
    numbered(machine, first, &[push_sets_upstream()])
}

/// What git is given under a credential the hub set: `config`, then the worker's settings, in place of any `machine`
/// gives git, so nothing inherited, such as a header with another token in it, changes how git logs in to GitHub.
pub(super) fn with_the_credential(machine: Environment, config: &Path) -> Environment {
    numbered(machine, 0, &[("include.path", config.as_os_str()), push_sets_upstream()])
}

fn push_sets_upstream() -> (&'static str, &'static OsStr) {
    (PUSH_SETS_UPSTREAM.0, OsStr::new(PUSH_SETS_UPSTREAM.1))
}

/// How many settings `GIT_CONFIG_COUNT` gives. Git refuses to run with one it can't read, so that counts as none, and
/// what's given in its place lets git run.
fn inherited(machine: &Environment) -> usize {
    machine.var(COUNT).and_then(|count| count.to_str()?.parse().ok()).unwrap_or(0)
}

fn numbered(environment: Environment, first: usize, settings: &[(&str, &OsStr)]) -> Environment {
    let given = settings.iter().zip(first..).fold(environment, |given, ((key, value), at)| {
        given.with(format!("GIT_CONFIG_KEY_{at}"), *key).with(format!("GIT_CONFIG_VALUE_{at}"), *value)
    });
    given.with(COUNT, (first + settings.len()).to_string())
}
