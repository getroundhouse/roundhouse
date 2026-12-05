use std::path::Path;

use super::{Confirmation, Place, area, listed, read};

#[test]
fn a_bold_paragraph_above_an_image_is_its_caption_and_says_whether_its_confirmed() {
    let text = "# Chats\n\n**A finished turn.** *Unconfirmed.*\n\n![A turn](screens/turn.png)\n\n\
                **The composer.**\n\n![The composer](screens/composer.png)\n";

    let area = area("chats.md", "Chats", text).unwrap();

    let screens: Vec<_> = area.screens().collect();
    assert_eq!(screens.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["turn", "composer"]);
    assert_eq!(screens[0].confirmation, Confirmation::Unconfirmed);
    assert_eq!(screens[1].confirmation, Confirmation::Confirmed);
    assert!(screens[0].caption.as_deref().unwrap().contains("A finished turn."));
    assert_eq!((screens[0].image.as_str(), screens[0].alt.as_str()), ("screens/turn.png", "A turn"));
    let blocks = &area.sections[0].blocks;
    assert!(blocks.iter().all(|block| block.html.is_empty()), "a caption isn't also a rule");
}

#[test]
fn a_run_of_images_shares_the_caption_above_it() {
    let text = "# Sidebar\n\n**Replies nobody has read.** *Unconfirmed.*\n\n![In the sidebar](screens/unread.png)\n\n\
                ![In the tab](screens/unread-tab.png)\n";

    let area = area("sidebar.md", "The sidebar", text).unwrap();

    let blocks = &area.sections[0].blocks;
    assert_eq!(blocks.len(), 1, "a run is one row");
    let screens = &blocks[0].screens;
    assert_eq!(screens.len(), 2);
    assert!(screens.iter().all(|screen| screen.confirmation == Confirmation::Unconfirmed));
    assert_eq!(screens[0].caption, screens[1].caption);
}

#[test]
fn an_image_below_anything_but_a_bold_paragraph_has_no_caption() {
    let text = "# Updates\n\n`Restart now` is a quiet button.\n\n![Finishing](screens/finishing.png)\n\n\
                - **A rule in a list.**\n\n![A dialog](screens/dialog.png)\n";

    let area = area("updates.md", "Updates", text).unwrap();

    assert!(area.screens().all(|screen| screen.confirmation == Confirmation::NoCaption));
    assert!(area.screens().all(|screen| screen.caption.is_none()));
    let words: String = area.sections[0].blocks.iter().map(|block| block.html.as_str()).collect();
    assert!(words.contains("is a quiet button") && words.contains("A rule in a list"));
}

#[test]
fn a_screen_under_a_rule_in_its_list_item_shows_that_rule() {
    let text = "# Workspaces\n\n- **The dialog asks what to work on,** and starts on it. *Unconfirmed.*\n\n\
                \x20 **The dialog, open.** *Unconfirmed.*\n\n\
                \x20 ![The dialog](screens/dialog.png)\n\
                - **Return presses Create.**\n";

    let area = area("workspaces.md", "Workspaces", text).unwrap();

    let blocks = &area.sections[0].blocks;
    assert_eq!(blocks.len(), 2, "each rule is a row");
    assert_eq!(blocks[0].lead.as_deref(), Some("<strong>The dialog asks what to work on,</strong>"));
    assert_eq!(blocks[0].screens.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["dialog"]);
    assert!(blocks[0].screens[0].caption.as_deref().unwrap().contains("The dialog, open."));
    assert!(blocks[0].html.contains("and starts on it") && !blocks[0].html.contains("The dialog, open"));
    assert_eq!(blocks[0].unconfirmed, 1, "its screen's caption is the screen's");
    assert!(blocks[1].screens.is_empty());
}

#[test]
fn a_screen_right_under_a_rule_is_captioned_by_it() {
    let text = "# Titles\n\n- **A title is one line.** *Unconfirmed.*\n\n  ![A long title](screens/long.png)\n";

    let area = area("workspaces.md", "Workspaces", text).unwrap();

    let block = &area.sections[0].blocks[0];
    assert!(block.html.contains("A title is one line."), "the rule keeps its words");
    assert_eq!(block.screens[0].confirmation, Confirmation::Unconfirmed);
}

#[test]
fn a_rule_reads_as_it_would_at_the_left_margin() {
    let text = "# Files\n\n- **Press `Cmd-P`,** then:\n  - type a name\n  - press Return\n\n\
                \x20 ```\n  src/\n    main.rs\n  ```\n";

    let area = area("files.md", "Files", text).unwrap();

    let block = &area.sections[0].blocks[0];
    assert_eq!(block.lead.as_deref(), Some("<strong>Press <code>Cmd-P</code>,</strong>"));
    assert!(block.html.contains("<li>type a name</li>\n<li>press Return</li>"), "{}", block.html);
    assert!(block.html.contains("<code>src/\n  main.rs\n</code>"), "{}", block.html);
}

#[test]
fn headings_split_an_area_into_sections_with_their_own_rules_and_screens() {
    let text = "# Workspaces\n\nWhat a workspace is.\n\n## Creating\n\n- **A rule.** *Unconfirmed.*\n\
                - **Another.** *Not built.*\n- **A third, mostly confirmed.** *Unconfirmed:* the copper.\n\n**The dialog.**\n\n![The dialog](screens/new.png)\n\n\
                ## Titles\n\n- **A title.** *Unconfirmed.*\n";

    let area = area("workspaces.md", "Workspaces", text).unwrap();

    assert_eq!(area.title, "Workspaces");
    let titles: Vec<_> = area.sections.iter().map(|section| section.title.as_deref()).collect();
    assert_eq!(titles, [None, Some("Creating"), Some("Titles")]);
    let creating = &area.sections[1].blocks;
    let marks: Vec<_> = creating.iter().map(|block| (block.unconfirmed, block.not_built)).collect();
    assert_eq!(marks, [(1, false), (0, true), (1, false), (0, false)]);
    assert_eq!(creating[3].screens.len(), 1);
    assert!(creating.iter().all(|block| !block.html.contains("The dialog")), "a caption isn't a rule");
    assert_eq!(area.sections[2].blocks.len(), 1);
}

#[test]
fn the_readme_lists_the_areas_in_its_order() {
    let readme = "# Product spec\n\n| File | Covers |\n|---|---|\n| `workspaces.md` | Workspaces |\n\
                  | `chats.md` | Chats, and their titles |\n\nA paragraph naming `look.md`.\n";

    let areas = listed(readme);

    assert_eq!(
        areas,
        [
            ("workspaces.md".to_string(), "Workspaces".to_string()),
            ("chats.md".into(), "Chats, and their titles".into())
        ]
    );
}

#[test]
fn the_spec_reads_with_every_area_it_lists() {
    let spec = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/spec");
    let readme = std::fs::read_to_string(spec.join("README.md")).unwrap();

    let index = read(&spec).unwrap();

    assert_eq!(index.areas.len(), listed(&readme).len());
    assert!(index.areas.iter().all(|area| !area.title.is_empty() && !area.sections.is_empty()));
    let images = index.files().flat_map(super::Area::screens);
    let missing = images.filter(|screen| screen.size.is_none() && !lfs_pointer(&spec.join(&screen.image)));
    let missing: Vec<_> = missing.map(|screen| &screen.image).collect();
    assert!(
        missing.is_empty(),
        "images the spec shows that aren't PNGs, or Git LFS's pointers, where it says: {missing:?}"
    );
}

/// Whether the file at `path` is an LFS pointer rather than the image, as in a checkout that hasn't fetched the images,
/// such as CI's.
fn lfs_pointer(path: &Path) -> bool {
    std::fs::read(path).is_ok_and(|bytes| bytes.starts_with(b"version https://git-lfs.github.com/spec/v1\n"))
}

#[test]
fn a_file_the_parser_panics_on_is_refused_as_one_it_cant_read() {
    // A text the parser panics on, as the comment on it in the workspace's manifest says.
    let text = "# Chats\n\na\n===\n---\nb\n===\n";

    let error = area("chats.md", "Chats", text).err().expect("refused");

    assert_eq!(error.to_string(), "chats.md: the parser panicked");
}

#[test]
fn a_table_is_read_as_its_cells_each_as_html() {
    let text = "# Look\n\n**Every step, by its name.**\n\n| Name | Room | For |\n|---|---|---|\n| **Steps** | | |\n\
                | `Small` | 8px | Between a `name` and its words, \\| or not |\n";

    let area = area("look.md", "Look", text).unwrap();

    let blocks = &area.sections[0].blocks;
    assert!(blocks[0].table.is_none(), "a caption isn't a table");
    let table = blocks[1].table.as_ref().unwrap();
    assert_eq!(table.header, ["Name", "Room", "For"]);
    assert_eq!(table.rows[0], ["<strong>Steps</strong>", "", ""]);
    assert_eq!(table.rows[1], ["<code>Small</code>", "8px", "Between a <code>name</code> and its words, | or not"]);
}

#[test]
fn a_heading_under_a_heading_is_a_section_one_deeper_and_the_one_above_holds_no_blocks() {
    let text = "# Look\n\n## Space and shape\n\n### Space\n\n- **A rule.**\n\n### Corners\n\n- **Another.**\n";

    let area = area("look.md", "Look", text).unwrap();

    let sections: Vec<_> = area.sections.iter().map(|s| (s.title.as_deref(), s.depth, s.blocks.len())).collect();
    assert_eq!(sections, [(Some("Space and shape"), 2, 0), (Some("Space"), 3, 1), (Some("Corners"), 3, 1)]);
}

#[test]
fn a_sheets_places_are_read_from_beside_its_image_and_any_other_screen_has_none() {
    let spec = tempfile::tempdir().unwrap();
    let write = |file: &str, text: &str| std::fs::write(spec.path().join(file), text).unwrap();
    std::fs::create_dir(spec.path().join("screens")).unwrap();
    write("README.md", "| File | Covers |\n|---|---|\n| `look.md` | The foundations |\n");
    write("look.md", "# Look\n\n![Every step](screens/spaces.png)\n\n![The pane](screens/pane.png)\n");
    write("screens/spaces.json", r#"{ "look::Space": { "Small": { "x": 2, "y": 4, "width": 6, "height": 8 } } }"#);

    let index = read(spec.path()).unwrap();

    let screens: Vec<_> = index.areas[0].screens().collect();
    assert_eq!(screens[0].places["look::Space"]["Small"], Place { x: 2, y: 4, width: 6, height: 8 });
    assert!(screens[1].places.is_empty());
}

#[test]
fn places_that_cant_be_read_are_refused() {
    let spec = tempfile::tempdir().unwrap();
    let write = |file: &str, text: &str| std::fs::write(spec.path().join(file), text).unwrap();
    std::fs::create_dir(spec.path().join("screens")).unwrap();
    write("README.md", "| File | Covers |\n|---|---|\n| `look.md` | The foundations |\n");
    write("look.md", "# Look\n\n![Every step](screens/spaces.png)\n");
    write("screens/spaces.json", r#"{ "look::Space": { "Small": [2, 4] } }"#);

    let error = read(spec.path()).err().expect("refused");

    assert!(error.to_string().contains("spaces.json"), "{error}");
}

#[test]
fn a_rule_is_named_by_its_bold_words_and_a_caption_is_not() {
    let text = "# Chats\n\n- **A command's title is what the agent said it's doing,** with the command beside it.\n\n  \
                **Commands, one opened.**\n\n  ![Commands](screens/tool-commands.png)\n\n- A rule with no words in bold.\n";

    let area = area("chats.md", "Chats", text).unwrap();

    let slugs: Vec<_> = area.sections[0].blocks.iter().map(|block| block.slug.as_deref()).collect();
    assert_eq!(slugs, [Some("a-command-s-title-is-what-the-agent-said-it-s-doing"), None]);
}

/// A test names a rule by its slug, which would be ambiguous if two rules in a file shared it.
#[test]
fn no_two_rules_in_a_file_of_the_spec_start_with_the_same_words() {
    let index = read(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/spec")).unwrap();
    assert!(index.areas.len() > 10, "found only {} areas, so this isn't reading the spec", index.areas.len());

    let shared: Vec<_> = index
        .files()
        .flat_map(|area| {
            let mut slugs: Vec<_> = area.blocks().flat_map(|block| &block.slug).collect();
            slugs.sort();
            let shared: Vec<_> =
                slugs.windows(2).filter(|pair| pair[0] == pair[1]).map(|pair| pair[0].clone()).collect();
            shared.into_iter().map(|slug| format!("{}: {slug}", area.file))
        })
        .collect();

    assert!(shared.is_empty(), "reword one of each, since a test names a rule by these words: {shared:?}");
}

/// A spec with one area, `chats.md`, whose file lists a part, which lists one too, and names a file that isn't one.
fn spec_with_parts() -> tempfile::TempDir {
    let spec = tempfile::tempdir().unwrap();
    let write = |file: &str, text: &str| std::fs::write(spec.path().join(file), text).unwrap();
    std::fs::create_dir_all(spec.path().join("chats/tool-calls")).unwrap();
    write("README.md", "| File | Covers |\n|---|---|\n| `chats.md` | Chats |\n");
    write(
        "chats.md",
        "# Chats\n\n| File | Covers |\n|---|---|\n| `chats/tool-calls.md` | What the agent did |\n\
         | `CLAUDE.md` | A file an agent reads |\n",
    );
    write(
        "chats/tool-calls.md",
        "# Tool calls\n\n- **A failure is never hidden.** *Unconfirmed.*\n\n  ![A failure](../screens/failure.png)\n\n\
         | File | Covers |\n|---|---|\n| `chats/tool-calls/commands.md` | Commands |\n",
    );
    write("chats/tool-calls/commands.md", "# Commands\n\n![A command](../../screens/command.png)\n");
    spec
}

#[test]
fn a_file_lists_its_parts_files_which_are_read_after_it_however_deep() {
    let spec = spec_with_parts();

    let index = read(spec.path()).unwrap();

    let files: Vec<_> = index.files().map(|file| (file.file.as_str(), file.title.as_str())).collect();
    let read =
        [("chats.md", "Chats"), ("chats/tool-calls.md", "Tool calls"), ("chats/tool-calls/commands.md", "Commands")];
    assert_eq!(files, read);
    assert_eq!(index.areas[0].parts[0].covers, "What the agent did");
}

/// A file has one place to be listed, so that where it is says what it's a part of.
#[test]
fn a_part_listed_by_a_file_above_the_one_its_folder_is_named_for_is_refused() {
    let spec = spec_with_parts();
    let chats = "# Chats\n\n| File | Covers |\n|---|---|\n| `chats/tool-calls.md` | What the agent did |\n\
                 | `chats/tool-calls/commands.md` | Commands |\n";
    std::fs::write(spec.path().join("chats.md"), chats).unwrap();
    std::fs::write(spec.path().join("chats/tool-calls.md"), "# Tool calls\n").unwrap();

    let error = read(spec.path()).err().expect("refused");

    assert!(error.to_string().contains("\"chats/tool-calls/commands.md\""), "{error}");
}

/// What holds the spec to having no rule marked *Unconfirmed* reads it with `files`, so it has to see a part's.
#[test]
fn a_rule_in_a_part_s_file_is_read_with_its_mark_and_its_screen_from_the_spec() {
    let spec = spec_with_parts();

    let index = read(spec.path()).unwrap();

    let marks: Vec<_> = index.files().map(|file| file.blocks().map(|block| block.unconfirmed).sum::<usize>()).collect();
    assert_eq!(marks, [0, 1, 0]);
    let screens: Vec<_> = index.files().flat_map(super::Area::screens).map(|screen| screen.image.as_str()).collect();
    assert_eq!(screens, ["screens/failure.png", "screens/command.png"]);
}

#[test]
fn a_file_nothing_lists_is_refused_so_none_goes_unread() {
    let spec = spec_with_parts();
    std::fs::write(spec.path().join("chats/thinking.md"), "# Thinking\n").unwrap();

    let error = read(spec.path()).err().expect("refused");

    assert!(error.to_string().contains("\"chats/thinking.md\""), "{error}");
    assert!(!error.to_string().contains("tool-calls.md"), "{error}");
}

#[test]
fn a_file_s_words_leave_out_its_screens_and_their_captions() {
    let text = "# Tool calls\n\nWhat the agent did.\n\n## Failures\n\n- **A failure is never hidden.** It says why.\n\n  \
                **A failed command, closed.**\n\n  ![A failure](screens/failure.png)\n\n\
                **Every kind of call.**\n\n![The kinds](screens/kinds.png)\n";

    let area = area("chats.md", "Chats", text).unwrap();

    // "Tool calls", "Failures", "What the agent did." and "- **A failure is never hidden.** It says why." without the
    // list's dash.
    assert_eq!(area.words(), 2 + 1 + 4 + 8);
}

#[test]
fn an_image_is_found_from_the_spec_whichever_folder_its_file_is_in() {
    let from = super::document::from_the_spec;

    assert_eq!(from("chats.md", "screens/chat.png"), "screens/chat.png");
    assert_eq!(from("chats/tool-calls.md", "../screens/phone/chat.png"), "screens/phone/chat.png");
    assert_eq!(from("chats.md", "../../apps/desktop/icon.png"), "../../apps/desktop/icon.png");
}
