use process::Environment;

/// The variables `git rev-parse --local-env-vars` lists, which git takes out when it runs a command in another
/// repository, but for `GIT_CONFIG_PARAMETERS` and `GIT_CONFIG_COUNT`, which go on to it. It keeps those only older
/// gits read.
const OF_A_REPOSITORY: [&str; 14] = [
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_CONFIG",
    "GIT_OBJECT_DIRECTORY",
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_IMPLICIT_WORK_TREE",
    "GIT_GRAFT_FILE",
    "GIT_INDEX_FILE",
    "GIT_NO_REPLACE_OBJECTS",
    "GIT_REPLACE_REF_BASE",
    "GIT_PREFIX",
    // Listed by git before 2.40, most of whose commands refuse to run with it set, as `git status` does.
    "GIT_INTERNAL_SUPER_PREFIX",
    "GIT_SHALLOW_FILE",
    "GIT_COMMON_DIR",
];

/// One set where the worker started, as in a git hook or a shell with `GIT_DIR` exported, would point the git of every
/// workspace, and everything run in it, at that repository. *Unconfirmed:* taking them out of every process the worker
/// starts, by git's own list.
pub(crate) fn in_no_repository(machine: Environment) -> Environment {
    OF_A_REPOSITORY.into_iter().fold(machine, Environment::without)
}

#[cfg(test)]
mod tests {
    use std::ffi::OsStr;
    use std::process::Command;

    use super::*;
    use crate::testing::given;

    /// The settings a command was given, which git hands on to one in another repository.
    const HANDED_ON: [&str; 2] = ["GIT_CONFIG_PARAMETERS", "GIT_CONFIG_COUNT"];

    /// The list can have more than this machine's git names, since it keeps those of older gits.
    #[test]
    fn they_re_every_one_this_machine_s_git_says_is_of_a_repository_but_its_settings() {
        let dir = tempfile::tempdir().unwrap();

        let listed = process::testing::git(dir.path(), &["rev-parse", "--local-env-vars"]);

        let of_a_repository: Vec<&str> = listed.lines().filter(|name| !HANDED_ON.contains(name)).collect();
        let missing: Vec<&&str> = of_a_repository.iter().filter(|name| !OF_A_REPOSITORY.contains(name)).collect();
        assert!(missing.is_empty(), "git reads these as of a repository, which the worker hands on: {missing:?}");
        assert!(of_a_repository.contains(&"GIT_DIR"), "git listed {listed:?}");
    }

    #[test]
    fn a_process_has_none_of_them_but_its_settings_whether_it_inherits_them_or_was_given_them() {
        let machine = given().with("GIT_DIR", "/elsewhere/.git").with("GIT_CONFIG_COUNT", "1");
        let mut git = Command::new("git");
        git.env("GIT_INDEX_FILE", "/elsewhere/.git/index");

        in_no_repository(machine).apply(&mut git);

        let given = |name: &str| git.get_envs().find(|(set, _)| *set == OsStr::new(name)).map(|(_, value)| value);
        for name in OF_A_REPOSITORY {
            assert_eq!(given(name), Some(None), "{name} is taken out");
        }
        assert_eq!(given("GIT_CONFIG_COUNT"), Some(Some(OsStr::new("1"))));
    }
}
