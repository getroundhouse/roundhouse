use spec_index::{Index, LinkedPicture, LinkedTest, Size, area};

use super::{draw, write};

fn index(text: &str) -> Index {
    let mut area = area("menus.md", "Menus & <dialogs>", text).unwrap();
    let blocks = area.sections.iter_mut().flat_map(|section| &mut section.blocks);
    for screen in blocks.flat_map(|block| &mut block.screens) {
        screen.size = Some(Size { width: 1200, height: 800 });
    }
    Index { areas: vec![area] }
}

#[test]
fn the_spec_shows_as_html_and_what_the_page_says_about_it_is_escaped() {
    let text = "# Menus & <dialogs>\n\n- **A rule** with `code`.\n\n**The menu.** *Unconfirmed.*\n\n\
                ![A \"menu\"](screens/menu.png)\n";

    let page = draw(&index(text)).into_string();

    assert!(page.contains("<h2>Menus &amp; &lt;dialogs&gt;</h2>"), "{page}");
    assert!(page.contains("<span class=\"lead\"><strong>A rule</strong></span>"), "{page}");
    assert!(page.contains("<p><strong>A rule</strong> with <code>code</code>.</p>"), "{page}");
    assert!(page.contains("alt=\"A &quot;menu&quot;\""), "{page}");
}

#[test]
fn each_screen_shows_its_status_at_its_size_in_the_app_with_its_marks_picked_out() {
    let text = "# Menus\n\n- **A rule.** *Unconfirmed:* the copper.\n\n**The menu.** *Unconfirmed.*\n\n\
                ![The menu](screens/menu.png)\n";

    let page = draw(&index(text)).into_string();

    let rule = "<div class=\"row to-confirm\"><div class=\"words\"><details><summary><span class=\"lead\">\
                <strong>A rule.</strong></span> <em class=\"mark unconfirmed\">Unconfirmed</em> \
                <span class=\"no-picture\">No picture</span> <span class=\"no-test\">No test</span></summary>";
    assert!(page.contains(rule), "{page}");

    assert!(page.contains("<figure class=\"screen unconfirmed\" id=\"screen-menu\">"), "{page}");
    assert!(page.contains("src=\"screens/menu.png\" width=\"600\" height=\"400\""), "{page}");
    assert!(page.contains("<em class=\"mark unconfirmed\">Unconfirmed:</em> the copper."), "{page}");
}

#[test]
fn the_page_is_written_with_its_index_and_the_spec_s_screens_as_they_are_now() {
    let spec = tempfile::tempdir().unwrap();
    let out = tempfile::tempdir().unwrap();
    std::fs::create_dir(spec.path().join("screens")).unwrap();
    std::fs::write(spec.path().join("screens/menu.png"), "the menu").unwrap();
    std::fs::create_dir(spec.path().join("screens/phone")).unwrap();
    std::fs::write(spec.path().join("screens/phone/chat.png"), "a phone's chat").unwrap();
    std::fs::create_dir(out.path().join("screens")).unwrap();
    std::fs::write(out.path().join("screens/dropped.png"), "a screen the spec dropped").unwrap();

    let page = write(&index("# Menus\n"), spec.path(), out.path()).unwrap();

    assert!(std::fs::read_to_string(page).unwrap().contains("<h1>The spec</h1>"));
    assert!(std::fs::read_to_string(out.path().join("index.json")).unwrap().contains("\"menus.md\""));
    assert_eq!(std::fs::read_to_string(out.path().join("screens/menu.png")).unwrap(), "the menu");
    assert_eq!(std::fs::read_to_string(out.path().join("screens/phone/chat.png")).unwrap(), "a phone's chat");
    assert!(!out.path().join("screens/dropped.png").exists());
}

#[test]
fn a_heading_under_a_heading_is_drawn_a_level_down_and_the_page_links_the_design_systems() {
    let text = "# Look\n\n## Space and shape\n\n### Space\n\n- **A rule.**\n";

    let page = draw(&index(text)).into_string();

    assert!(page.contains("<div class=\"part\"><h3>Space and shape</h3></div>"), "{page}");
    assert!(page.contains("<div class=\"part\"><h4>Space</h4>"), "{page}");
    assert!(page.contains("<a class=\"design\" href=\"design.html\">The design system</a>"), "{page}");
}

#[test]
fn a_rule_lists_its_tests_and_one_holding_an_agent_s_choice_puts_it_up_to_confirm() {
    let mut index = index("# Menus\n\n- **A rule.** Its detail.\n");
    let test =
        LinkedTest { name: "holds_a_choice".into(), path: "crates/x/src/lib.rs".into(), line: 3, unconfirmed: true };
    index.areas[0].sections[0].blocks[0].tests.push(test);

    let page = draw(&index).into_string();

    assert!(page.contains("<div class=\"row to-confirm\">"), "{page}");
    assert!(page.contains("<strong>A rule.</strong></span> <em class=\"mark unconfirmed\">Unconfirmed</em>"), "{page}");
    assert!(page.contains("<li>holds a choice <em class=\"mark unconfirmed\">Unconfirmed</em> "), "{page}");
    assert!(page.contains("<code class=\"where\">crates/x/src/lib.rs:3</code>"), "{page}");
    assert!(!page.contains("No test") && page.contains("0 rules with no test"), "{page}");
}

#[test]
fn a_rule_no_test_names_says_so() {
    let page = draw(&index("# Menus\n\n- **A rule.** Its detail.\n- **Another.** *Not built.*\n")).into_string();

    assert_eq!(page.matches("<span class=\"no-test\">No test</span>").count(), 1, "{page}");
    assert!(page.contains("1 rules with no test"), "{page}");
}

#[test]
fn a_feature_s_file_is_drawn_after_its_area_s_and_reached_from_the_header() {
    let mut index = index("# Menus\n\n- **A rule.** Its detail.\n");
    let feature = area("menus/tray.md", "The menu bar's item", "# The tray\n\n- **A rule of the tray.**\n").unwrap();
    index.areas[0].parts.push(feature);

    let page = draw(&index).into_string();

    let (area, feature) = (page.find("<section class=\"area\" id=\"menus.md\">"), page.find("id=\"menus/tray.md\">"));
    assert!(area.is_some() && area < feature, "{page}");
    assert!(page.contains("<a href=\"#menus/tray.md\">The tray</a>"), "{page}");
    assert!(page.contains("<a href=\"../../docs/spec/menus/tray.md\">menus/tray.md</a>"), "{page}");
}

#[test]
fn a_picture_that_names_a_rule_shows_beside_it_though_its_file_doesn_t_show_it() {
    let mut index = index("# Menus\n\n- **A rule.** Its detail.\n");
    let picture = LinkedPicture {
        name: "menu-open".into(),
        image: "screens/menu-open.png".into(),
        size: Some(Size { width: 1200, height: 800 }),
        unconfirmed: true,
        path: "apps/desktop/tests/ui/gallery/menus.rs".into(),
        line: 12,
    };
    index.areas[0].sections[0].blocks[0].pictures.push(picture);

    let page = draw(&index).into_string();

    assert!(page.contains("<figure class=\"screen linked unconfirmed\" id=\"screen-menu-open\">"), "{page}");
    assert!(page.contains("src=\"screens/menu-open.png\" width=\"600\" height=\"400\""), "{page}");
    assert!(page.contains("<code class=\"where\">apps/desktop/tests/ui/gallery/menus.rs:12</code>"), "{page}");
    assert!(!page.contains("No picture") && page.contains("0 of 1 screens confirmed"), "{page}");
    assert!(page.contains("0 rules with no picture"), "{page}");
    let up_to_confirm = page.contains("<div class=\"row to-confirm\">");
    assert!(!up_to_confirm, "a picture is the design's to confirm, so it doesn't put its rule up to confirm");
}
