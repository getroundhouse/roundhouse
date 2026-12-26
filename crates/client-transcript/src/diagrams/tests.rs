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

#[test]
fn a_diagram_that_names_a_layout_is_drawn_in_the_apps() {
    let flowchart = "flowchart TD\n  A[Ask] --> B[Build]\n  A --> C[Check]";
    let plain = drawn(flowchart).expect("drawn");
    let named = drawn(&format!("---\nconfig:\n  layout: elk\n---\n{flowchart}")).expect("drawn");
    assert_eq!(named, plain);
    let state = "stateDiagram-v2\n  [*] --> Idle\n  Idle --> Running";
    assert_eq!(drawn(&format!("%%{{init: {{\"layout\": \"elk\"}}}}%%\n{state}")), drawn(state));
}

#[test]
fn a_diagram_can_ask_for_the_hand_drawn_look() {
    let flowchart = "flowchart TD\n  A[Ask] --> B[Build]";
    let by_hand = drawn(&format!("---\nconfig:\n  look: handDrawn\n---\n{flowchart}")).expect("drawn");
    assert_ne!(Some(by_hand), drawn(flowchart));
}

fn not_drawn(text: &str) -> String {
    svg(text, &palette()).expect_err("not drawn").said()
}

#[test]
fn a_diagram_that_cant_be_drawn_says_why() {
    let label = "flowchart LR\n  A --> B\n  B[Ask --> C";
    let mistake = "Line 3: Unterminated node label (missing `]`)";
    assert_eq!(not_drawn(label), mistake, "a label left open");
    let after = |before: &str| not_drawn(&format!("{before}{}", label.split_once('\n').unwrap().1));
    let below_front_matter = "Line 6: Unterminated node label (missing `]`)";
    assert_eq!(after("---\ntitle: Routes\n---\nflowchart LR\n"), below_front_matter, "counted from the text's start");
    assert_eq!(not_drawn(&label.replace("A --> B", "A[Café ☕] --> B")), mistake, "counted in lines, not bytes");
    assert_eq!(not_drawn("This is just words."), "No Mermaid diagram type detected");
    assert_eq!(not_drawn(""), "No Mermaid diagram type detected", "nothing");
    assert_eq!(not_drawn("sankey-beta\n a,b,1"), "Roundhouse doesn't draw sankey diagrams");
    let long = format!("flowchart LR\n{}", "  A --> B\n".repeat(7000));
    assert_eq!(not_drawn(&long), "Too long to draw", "too long to start");
}

#[test]
fn inline_and_class_fills_tint_the_shape_its_edge_and_its_words_together() {
    let text = "flowchart LR
        A[Start] --> B[Ready] --> C[(Store)] --> D{Retry} --> E((Wait)) --> F[Stop]
        style B fill:#d4edda,color:#155724,stroke:#123456,stroke-width:3px
        classDef data fill:#6429bc,color:white,stroke:blue
        class C data
        style D fill:#f8d7da
        style E fill:gold
        style F fill:#fff3cd,color:#856404";
    let svg = drawn(text).expect("drawn");
    let options = usvg::Options { fontdb: image_view::system_fonts(), ..usvg::Options::default() };
    let tree = usvg::Tree::from_str(&svg, &options).unwrap();
    let rendered = tree.to_string(&usvg::WriteOptions { preserve_text: true, ..usvg::WriteOptions::default() });

    let doc = usvg::roxmltree::Document::parse(&rendered).unwrap();
    let colors = look::Colors::dark();
    let check = |label: &str, fill, edge, text| {
        let words = doc.descendants().find(|node| node.is_text() && node.text() == Some(label)).unwrap();
        let group = words.ancestors().find(|node| node.has_attribute("id")).unwrap();
        let shape = group.descendants().find(|node| node.has_tag_name("path")).unwrap();
        assert_eq!(shape.attribute("fill"), Some(look::hex(fill).as_str()), "{label}");
        assert_eq!(shape.attribute("stroke"), Some(look::hex(edge).as_str()), "{label}");
        let ink = words.ancestors().find_map(|node| node.attribute("fill"));
        assert_eq!(ink, Some(look::hex(text).as_str()), "{label}");
    };
    check("Start", colors.raised, colors.control_edge, colors.text);
    for (label, color) in
        [("Ready", 0xd4_edda), ("Store", 0x64_29bc), ("Retry", 0xf8_d7da), ("Wait", 0xff_d700), ("Stop", 0xff_f3cd)]
    {
        let tint = look::Tint::on(gpui_kit::rgb(color).into(), colors.pane);
        check(label, colors.pane.blend(tint.fill), colors.pane.blend(tint.edge), tint.text);
    }
    assert!(rendered.contains("stroke-width=\"3\""));
}
