use std::ffi::OsStr;
use std::path::Path;

use process::Environment;

use super::files::GH_CONFIG_DIR;
use crate::aws::{CONFIG_FILE, CREDENTIALS_FILE, NO_MACHINE_ROLE, READS_CONFIG};

/// Has a plain `git push` of a branch with no upstream, as each branch Roundhouse makes starts, set the one it pushes
/// to, which is how the hub finds the branch's pull request. Git gives the environment's config precedence over the
/// person's, so this holds over their `false`. A push that names what it pushes, or pushes to an address, sets none.
const PUSH_SETS_UPSTREAM: (&str, &str) = ("push.autoSetupRemote", "true");

const COUNT: &str = "GIT_CONFIG_COUNT";

/// What git is given under the machine's login: the settings `machine` already gives git, which are the person's, then
/// the worker's.
pub(super) fn under_the_machines_login(machine: Environment) -> Environment {
    let first = count(&machine);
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

/// What an agent's commands must have of `given`, even where its CLI filters what they inherit: the variables that give
/// git, `gh` and AWS's tools their settings, the machine's before the worker's. None if one isn't text, since part of
/// them would leave git a count with a key missing, which it refuses to run with.
pub(crate) fn required_environment(given: &Environment) -> Vec<(String, String)> {
    let numbered = (0..count(given)).flat_map(|at| [format!("GIT_CONFIG_KEY_{at}"), format!("GIT_CONFIG_VALUE_{at}")]);
    let names = [COUNT.to_string()]
        .into_iter()
        .chain(numbered)
        .chain([GH_CONFIG_DIR, CONFIG_FILE, CREDENTIALS_FILE, READS_CONFIG, NO_MACHINE_ROLE].map(String::from));
    let as_text = |name: String| given.var(&name).map(|value| value.into_string().map(|value| (name, value)));
    names.filter_map(as_text).collect::<Result<_, _>>().unwrap_or_default()
}

/// How many settings `GIT_CONFIG_COUNT` gives. Git refuses to run with one it can't read, so that counts as none, and
/// what's given in its place lets git run.
fn count(environment: &Environment) -> usize {
    environment.var(COUNT).and_then(|count| count.to_str()?.parse().ok()).unwrap_or(0)
}

fn numbered(environment: Environment, first: usize, settings: &[(&str, &OsStr)]) -> Environment {
    let given = settings.iter().zip(first..).fold(environment, |given, ((key, value), at)| {
        given.with(format!("GIT_CONFIG_KEY_{at}"), *key).with(format!("GIT_CONFIG_VALUE_{at}"), *value)
    });
    given.with(COUNT, (first + settings.len()).to_string())
}
