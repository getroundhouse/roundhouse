use anyhow::{Result, bail};

use crate::{Found, Index};

impl Index {
    /// Puts each test under the rule it names. A test that names a rule the spec doesn't have is refused, as its build
    /// is, so the page never leaves one out.
    pub fn link(&mut self, found: Vec<Found>) -> Result<()> {
        let mut unknown = Vec::new();
        for Found { file, rule, test } in found {
            let named = self.areas.iter_mut().find_map(|area| {
                if area.file == file {
                    Some(area)
                } else {
                    area.features.iter_mut().find(|feature| feature.file == file)
                }
            });
            let blocks = named.into_iter().flat_map(|file| &mut file.sections).flat_map(|section| &mut section.blocks);
            match blocks.into_iter().find(|block| block.slug.as_deref() == Some(rule.as_str())) {
                Some(block) => block.tests.push(test),
                None => unknown.push(format!("{}:{} names {file}, \"{rule}\"", test.path, test.line)),
            }
        }
        if !unknown.is_empty() {
            bail!("these tests name rules the spec doesn't have: {unknown:?}");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::{Found, Index, LinkedTest, area};

    fn found(rule: &str) -> Found {
        let test =
            LinkedTest { name: "holds_it".into(), path: "crates/x/src/lib.rs".into(), line: 3, unconfirmed: true };
        Found { file: "chats.md".into(), rule: rule.into(), test }
    }

    #[test]
    fn a_test_goes_under_the_rule_it_names_and_one_naming_no_rule_is_refused() {
        let chats = area("chats.md", "Chats", "# Chats\n\n- **A call is one line,** whatever the tool.\n").unwrap();
        let mut index = Index { areas: vec![chats] };

        index.link(vec![found("a-call-is-one-line")]).unwrap();
        let error = index.link(vec![found("a-call-is-two-lines")]).unwrap_err();

        assert_eq!(index.areas[0].sections[0].blocks[0].tests, [found("a-call-is-one-line").test]);
        assert!(error.to_string().contains("crates/x/src/lib.rs:3"), "{error}");
    }

    #[test]
    fn a_test_goes_under_a_rule_in_a_feature_s_file() {
        let mut chats = area("chats.md", "Chats", "# Chats\n").unwrap();
        let text = "# Tool calls\n\n- **A call is one line,** whatever the tool.\n";
        chats.features.push(area("chats/tool-calls.md", "What the agent did", text).unwrap());
        let mut index = Index { areas: vec![chats] };
        let named = Found { file: "chats/tool-calls.md".into(), ..found("a-call-is-one-line") };

        index.link(vec![named]).unwrap();

        assert_eq!(index.areas[0].features[0].sections[0].blocks[0].tests.len(), 1);
    }

    #[test]
    fn a_rule_lacks_a_test_until_one_names_it_unless_none_of_it_is_built() {
        let text = "# Chats\n\n- **A call is one line,** whatever the tool.\n- **A call opens.** *Not built:* its block.\n\
                    - **A call can be pinned.** *Not built.*\n- A sentence that isn't a rule.\n\n**A caption.**\n\n\
                    ![A call](screens/call.png)\n";
        let mut index = Index { areas: vec![area("chats.md", "Chats", text).unwrap()] };
        let lacking = |index: &Index| -> Vec<String> {
            let blocks = index.areas[0].blocks().filter(|block| block.lacks_a_test());
            blocks.filter_map(|block| block.slug.clone()).collect()
        };

        assert_eq!(lacking(&index), ["a-call-is-one-line", "a-call-opens"]);
        index.link(vec![found("a-call-is-one-line")]).unwrap();

        assert_eq!(lacking(&index), ["a-call-opens"]);
    }

    /// The build checks a link only where it's built, so this checks one in code built only on a Mac, say, too.
    #[test]
    fn every_link_in_the_repo_names_a_rule_the_spec_has() {
        let repo = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut index = crate::read(&repo.join("docs/spec")).unwrap();

        index.link(crate::linked_tests(&repo).unwrap()).unwrap();
    }
}
