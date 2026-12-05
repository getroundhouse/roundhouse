use super::{Palette, svg};

fn palette() -> Palette {
    Palette::from(&look::Colors::dark())
}

fn drawn(text: &str) -> Option<String> {
    svg(text, &palette()).ok().map(|svg| String::from_utf8(svg).expect("SVG is text"))
}

#[test]
fn a_diagram_is_drawn_as_svg_in_the_apps_colours_and_its_font() {
    let drawn = drawn("flowchart LR\n  A[Ask] --> B{Decide}\n  B -->|Yes| C[Build]").expect("drawn");

    assert!(drawn.trim_start().starts_with("<svg"), "{drawn}");
    for words in ["Ask", "Decide", "Build", "Yes"] {
        assert!(drawn.contains(words), "says {words}");
    }
    assert!(!drawn.contains("foreignObject"), "as plain text, which isn't only a browser's");
    let raised = look::hex(look::Colors::dark().raised);
    assert!(drawn.contains(&raised), "boxes filled with the app's raised colour, {raised}");
    let family = super::measuring::fonts().expect("a font").family.as_str();
    assert!(drawn.contains(family), "words in {family}, which they were measured in");
}

fn not_drawn(text: &str) -> String {
    svg(text, &palette()).expect_err("not drawn").said()
}

#[test]
fn a_diagram_that_cant_be_drawn_says_why() {
    assert_eq!(not_drawn("flowchart LR\n  A[Ask --> B"), "Line 2: Unterminated node label (missing `]`)");
    let label = "flowchart LR\n  A --> B\n  B -- \"now\", later --> C";
    let mistake = "Line 3: Invalid string token sequence in flowchart label";
    assert_eq!(not_drawn(label), mistake, "a label partly quoted");
    let after = |before: &str| not_drawn(&format!("{before}{}", label.split_once('\n').unwrap().1));
    let below_front_matter = "Line 6: Invalid string token sequence in flowchart label";
    assert_eq!(after("---\ntitle: Routes\n---\nflowchart LR\n"), below_front_matter, "counted from the text's start");
    assert_eq!(not_drawn(&label.replace("A --> B", "A[Café ☕] --> B")), mistake, "counted in lines, not bytes");
    assert_eq!(not_drawn("This is just words."), "No Mermaid diagram type detected");
    assert_eq!(not_drawn(""), "No Mermaid diagram type detected", "nothing");
    assert_eq!(not_drawn("sankey-beta\n a,b,1"), "Roundhouse doesn't draw sankey diagrams");
    let long = format!("flowchart LR\n{}", "  A --> B\n".repeat(7000));
    assert_eq!(not_drawn(&long), "Too long to draw", "too long to start");
}

#[test]
fn only_a_block_written_in_mermaid_is_a_diagram() {
    assert!(super::is_diagram(Some("mermaid")));
    assert!(super::is_diagram(Some("Mermaid")), "as GitHub reads it");
    assert!(!super::is_diagram(Some("rust")));
    assert!(!super::is_diagram(None));
}
