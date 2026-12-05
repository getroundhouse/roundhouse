use std::path::Path;

use anyhow::{Context as _, Result, bail};
use serde::Serialize;
use syn::visit::Visit;
use syn::{Expr, ExprLit, ExprStruct, Lit, Member};

use crate::folder::png_size;
use crate::{Area, Confirmation, Index, ScreenSpec, Size, sources_with};

/// The galleries whose images are in a folder of `docs/spec/screens/`, by where their code is.
const FOLDERS: &[(&str, &str)] = &[("apps/mobile-ios/", "phone/")];

/// What marks a gallery's source as saying something of a picture that the spec's own files don't: the rule it names,
/// or that it's unconfirmed.
const SAYS_MORE: &[&str] = &[".md#", ".md, unconfirmed"];

/// A gallery's picture, as its gallery writes it: one that names the rule it's of, which the rule's file doesn't show,
/// or one a file shows that the owner hasn't confirmed.
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub struct LinkedPicture {
    /// The screen's name, which is also its image's file name.
    pub name: String,
    /// From `docs/spec/`.
    pub image: String,
    pub size: Option<Size>,
    pub unconfirmed: bool,
    /// Where its gallery says its place in the spec, from the repo's root.
    pub path: String,
    pub line: usize,
}

/// A picture, and its place in the spec: the file in `docs/spec/`, and the slug of the rule it names there, or none
/// where the file shows it.
#[derive(Debug, PartialEq, Eq)]
pub struct FoundPicture {
    pub file: String,
    pub rule: Option<String>,
    pub picture: LinkedPicture,
}

/// Every picture in the repo at `repo` that names a rule, and every one a file shows that's unconfirmed.
pub fn linked_pictures(repo: &Path) -> Result<Vec<FoundPicture>> {
    let mut found = Vec::new();
    for (path, source) in sources_with(repo, SAYS_MORE)? {
        found.extend(in_source(&path, &source)?);
    }
    for picture in found.iter_mut().map(|found| &mut found.picture) {
        picture.size = png_size(&repo.join("docs/spec").join(&picture.image));
    }
    Ok(found)
}

/// The pictures in `source` that name a rule or are unconfirmed. A gallery writes a screen as a struct with its `name`
/// and its `spec`, each a string where the screen is written, so that's what's found, wherever in the file it is.
pub(crate) fn in_source(path: &str, source: &str) -> Result<Vec<FoundPicture>> {
    let file = syn::parse_file(source).with_context(|| format!("parsing {path}"))?;
    let mut screens = Screens { path, found: Vec::new(), wrong: Vec::new() };
    screens.visit_file(&file);
    if !screens.wrong.is_empty() {
        bail!("{path}: {}", screens.wrong.join(", "));
    }
    Ok(screens.found)
}

struct Screens<'a> {
    path: &'a str,
    found: Vec<FoundPicture>,
    wrong: Vec<String>,
}

impl Visit<'_> for Screens<'_> {
    fn visit_expr_struct(&mut self, screen: &ExprStruct) {
        let said = |named: &str| {
            let field =
                screen.fields.iter().find(|field| matches!(&field.member, Member::Named(name) if name == named));
            match field.map(|field| &field.expr) {
                Some(Expr::Lit(ExprLit { lit: Lit::Str(said), .. })) => Some(said),
                _ => None,
            }
        };
        if let (Some(name), Some(spec)) = (said("name"), said("spec")) {
            match ScreenSpec::parse(&spec.value()) {
                Ok(ScreenSpec { rule: None, unconfirmed: false, .. }) => {}
                Ok(ScreenSpec { file, rule, unconfirmed }) => {
                    let name = name.value();
                    let folder = FOLDERS.iter().find(|(code, _)| self.path.starts_with(code)).map_or("", |(_, to)| to);
                    let picture = LinkedPicture {
                        image: format!("screens/{folder}{name}.png"),
                        name,
                        size: None,
                        unconfirmed,
                        path: self.path.to_string(),
                        line: spec.span().start().line,
                    };
                    let rule = rule.map(str::to_string);
                    self.found.push(FoundPicture { file: file.to_string(), rule, picture });
                }
                Err(wrong) => self.wrong.push(wrong),
            }
        }
        syn::visit::visit_expr_struct(self, screen);
    }
}

impl Area {
    /// What's wrong with a picture naming a rule of this file, if anything: the file has no such rule, or it shows the
    /// picture too, when a picture has one place in the spec. `image` is the picture's, from `docs/spec/`.
    pub fn misnamed_by(&self, name: &str, image: &str, slug: &str) -> Option<String> {
        let file = &self.file;
        if !self.blocks().any(|block| block.slug.as_deref() == Some(slug)) {
            Some(format!("docs/spec/{file} has no rule \"{slug}\" for {name} to name"))
        } else if self.screens().any(|shown| shown.image == image) {
            Some(format!("docs/spec/{file} shows {name}, which names a rule of it too, so drop one"))
        } else {
            None
        }
    }
}

impl Index {
    /// Puts each picture under the rule it names, and marks unconfirmed each one a file shows that its gallery says
    /// is. One that names a rule the spec doesn't have is refused, and so is one its rule's file shows too, since a
    /// picture has one place in the spec, and one whose file doesn't show it.
    pub fn link_pictures(&mut self, found: Vec<FoundPicture>) -> Result<()> {
        let mut wrong = Vec::new();
        for FoundPicture { file, rule, picture } in found {
            let at = format!("{}:{}", picture.path, picture.line);
            let Some(named) = self.file_mut(&file) else {
                wrong.push(format!("{at} names {file}, which the spec doesn't have"));
                continue;
            };
            let Some(rule) = rule else {
                let blocks = named.sections.iter_mut().flat_map(|section| &mut section.blocks);
                match blocks.flat_map(|block| &mut block.screens).find(|shown| shown.image == picture.image) {
                    Some(shown) => shown.confirmation = Confirmation::Unconfirmed,
                    None => wrong.push(format!("{at}: docs/spec/{file} doesn't show {}", picture.name)),
                }
                continue;
            };
            if let Some(misnamed) = named.misnamed_by(&picture.name, &picture.image, &rule) {
                wrong.push(format!("{at}: {misnamed}"));
                continue;
            }
            let mut blocks = named.sections.iter_mut().flat_map(|section| &mut section.blocks);
            if let Some(block) = blocks.find(|block| block.slug.as_deref() == Some(rule.as_str())) {
                block.pictures.push(picture);
            }
        }
        if !wrong.is_empty() {
            bail!("these pictures don't have their place in the spec: {wrong:?}");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{SAYS_MORE, in_source, linked_pictures};
    use crate::{Confirmation, Index, area, sources_with};

    const SCREENS: &str = r#"
        pub(crate) const SCREENS: &[Screen] = &[
            Screen { name: "tool-files", spec: "chats/tool-calls/file-calls.md, unconfirmed", frame: CHAT },
            Screen { name: "tool-diff", spec: "chats/tool-calls/file-calls.md", frame: CHAT },
            Screen {
                name: "tool-patches",
                spec: "chats/tool-calls/file-calls.md#on-its-line, unconfirmed",
                frame: CHAT,
            },
        ];
        fn drawn() -> Screen {
            Screen { name: "tool-edit-preview", spec: "chats/tool-calls/file-calls.md#only-file-calls", frame: CHAT }
        }
    "#;

    fn index() -> Index {
        let text = "# File calls\n\n- **On its line:** the file.\n\n  **Files.**\n\n  \
                    ![Files](../../screens/tool-files.png)\n\n  **A diff.**\n\n  \
                    ![A diff](../../screens/tool-diff.png)\n\n- **Only file calls:** hovering.\n";
        Index { areas: vec![area("chats/tool-calls/file-calls.md", "Files", text).unwrap()] }
    }

    #[test]
    fn a_picture_that_names_a_rule_or_is_unconfirmed_is_found_wherever_its_screen_is_written() {
        let found = in_source("apps/desktop/tests/ui/gallery/tool_screens.rs", SCREENS).unwrap();

        let said = found.iter().map(|f| (&*f.picture.name, f.rule.as_deref(), f.picture.line, f.picture.unconfirmed));
        let said: Vec<_> = said.collect();
        assert_eq!(
            said,
            [
                ("tool-files", None, 3, true),
                ("tool-patches", Some("on-its-line"), 7, true),
                ("tool-edit-preview", Some("only-file-calls"), 12, false)
            ],
            "and not `tool-diff`, which its file shows and nothing more is said of"
        );
        assert_eq!(found[1].picture.image, "screens/tool-patches.png");
    }

    #[test]
    fn the_phone_s_picture_is_in_the_phone_s_folder() {
        let found = in_source("apps/mobile-ios/tests/ui/gallery/screens.rs", SCREENS).unwrap();

        assert_eq!(found[1].picture.image, "screens/phone/tool-patches.png");
    }

    #[test]
    fn a_picture_goes_under_the_rule_it_names() {
        let mut index = index();

        index.link_pictures(in_source("apps/desktop/tests/ui/gallery/tool_screens.rs", SCREENS).unwrap()).unwrap();

        let pictures = |rule: usize| -> Vec<&str> {
            let block = &index.areas[0].sections[0].blocks[rule];
            block.pictures.iter().map(|picture| picture.name.as_str()).collect()
        };
        assert_eq!((pictures(0), pictures(1)), (vec!["tool-patches"], vec!["tool-edit-preview"]));
    }

    #[test]
    fn a_picture_its_file_shows_is_unconfirmed_when_its_gallery_says_so_and_isn_t_under_its_rule_twice() {
        let mut index = index();

        index.link_pictures(in_source("apps/desktop/tests/ui/gallery/tool_screens.rs", SCREENS).unwrap()).unwrap();

        let shown: Vec<_> = index.areas[0].screens().map(|shown| (shown.name.as_str(), shown.confirmation)).collect();
        assert_eq!(shown, [("tool-files", Confirmation::Unconfirmed), ("tool-diff", Confirmation::Confirmed)]);
        let linked = index.areas[0].blocks().flat_map(|block| &block.pictures);
        assert!(linked.into_iter().all(|picture| picture.name != "tool-files"));
    }

    #[test]
    fn a_picture_with_no_such_rule_or_one_its_file_shows_too_is_refused() {
        let wrong = r#"
            const SCREENS: &[Screen] = &[
                Screen { name: "tool-search", spec: "chats/tool-calls/file-calls.md#opened" },
                Screen { name: "tool-files", spec: "chats/tool-calls/file-calls.md#on-its-line" },
                Screen { name: "tool-search", spec: "chats/tool-calls/file-calls.md, unconfirmed" },
            ];
        "#;
        let found = in_source("apps/desktop/tests/ui/gallery/tool_screens.rs", wrong).unwrap();

        let error = index().link_pictures(found).unwrap_err().to_string();

        assert!(error.contains("tool_screens.rs:3: docs/spec/chats/tool-calls/file-calls.md has no rule"), "{error}");
        assert!(
            error.contains("tool_screens.rs:4: docs/spec/chats/tool-calls/file-calls.md shows tool-files"),
            "{error}"
        );
        assert!(
            error.contains("tool_screens.rs:5: docs/spec/chats/tool-calls/file-calls.md doesn't show tool-search"),
            "{error}"
        );
    }

    /// A picture the page can't see would be left out of what the owner looks through, or shown as confirmed, so
    /// every place in a gallery that names a rule or says `unconfirmed` has to be one this finds, and not, say, a
    /// constant the screen takes its `spec` from.
    #[test]
    fn every_picture_in_the_repo_that_names_a_rule_or_is_unconfirmed_is_found_and_the_spec_has_its_place() {
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let galleries =
            sources_with(&repo, SAYS_MORE).unwrap().into_iter().filter(|(path, _)| path.contains("/gallery/"));
        let says_more = |line: &&str| SAYS_MORE.iter().any(|words| line.contains(words));
        let written: usize = galleries.map(|(_, source)| source.lines().filter(says_more).count()).sum();
        let mut index = crate::read(&repo.join("docs/spec")).unwrap();

        let found = linked_pictures(&repo).unwrap();

        assert_eq!(found.len(), written, "what a gallery says of a screen has to be in its own `spec`, as a string");
        index.link_pictures(found).unwrap();
    }
}
