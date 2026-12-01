use process::Environment;

/// In place of the test's own environment, so the product's git and `gh` read none of the person's config, hooks or
/// credentials. A test adds what the product would, never starting from an environment that adds nothing.
pub(crate) fn given() -> Environment {
    process::testing::git_environment().given()
}
