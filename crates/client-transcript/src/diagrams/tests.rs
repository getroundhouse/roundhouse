use usvg::roxmltree::{Document, Node};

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
    let raised = look::hex(look::Colors::dark().raised).to_uppercase();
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
    assert_eq!(not_drawn("wardley-beta\n title Kept"), "Roundhouse doesn't draw wardley diagrams");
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

    let doc = Document::parse(&rendered).unwrap();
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

#[test]
fn every_kind_the_app_says_it_draws_is_drawn() {
    for text in [
        "agentflow LR\n flow a[\"Review\"]\n b[\"Read\"]@{ shape: task }\n end",
        "architecture-beta\n service hub(server)[Hub]",
        "block-beta\n a[\"App\"]",
        "C4Container\n Person(a, \"You\", \"Asks\")",
        "classDiagram\n class Chat",
        "erDiagram\n PROJECT ||--o{ WORKSPACE : has",
        "eventmodeling\n\ntf 01 ui Composer",
        "flowchart LR\n A --> B",
        "gantt\n dateFormat YYYY-MM-DD\n section Build\n Sign :2026-12-01, 2d",
        "gitGraph\n commit",
        "ishikawa-beta\n Slow\n  Machine\n   Cold cache",
        "journey\n title Review\n section Read\n  Open: 4: You",
        "json\n{ \"port\": 4400 }",
        "kanban\n todo[To do]\n  a[Search]",
        "mindmap\n root((Release))\n  Build",
        "packet-beta\n 0-7: \"Version\"",
        "pie\n \"Passed\" : 11",
        "quadrantChart\n x-axis Low --> High\n Search: [0.2, 0.6]",
        "radar-beta\n axis a[\"Speed\"], b[\"Size\"], c[\"Looks\"]\n curve d[\"Now\"]{1, 2, 3}",
        "railroad-ebnf-beta\ndigit = \"0\" | \"1\" ;",
        "requirementDiagram\n element cache {\n type: crate\n }",
        "sankey-beta\nRuns,Passed,93",
        "sequenceDiagram\n App->>Hub: Ask",
        "stateDiagram-v2\n [*] --> Idle",
        "swimlane-beta LR\n subgraph You\n a[Ask]\n end",
        "timeline\n 2026 : Speech",
        "treeView-beta\n \"docs\"",
        "treemap-beta\n\"App\"\n \"text\": 48",
        "usecase-beta\nactor You(\"You\")\nStart(\"Start\")\nYou --> Start",
        "venn-beta\n set A[\"Desktop\"]",
        "xychart\n x-axis [Mon]\n bar [1]",
        "yaml\nname: CI",
    ] {
        let why = svg(text, &palette()).err();
        assert_eq!(why, None, "{text}");
    }
}

/// What it says along its axis of values, and whether it's drawn on its side.
fn chart(text: &str) -> (Vec<String>, bool) {
    let svg = drawn(text).expect("drawn");
    let doc = Document::parse(&svg).expect("SVG");
    let group = |class| doc.descendants().find(|node| node.attribute("class") == Some(class));
    let on_its_side = group("top-axis");
    let axis = on_its_side.or_else(|| group("left-axis")).expect("an axis of values");
    let words = axis.descendants().filter(Node::is_text).filter_map(|node| node.text());
    (words.map(str::trim).filter(|words| !words.is_empty()).map(Into::into).collect(), on_its_side.is_some())
}

#[test]
fn a_charts_bars_start_at_zero_unless_it_gives_a_range() {
    let of = |rest: &str| chart(&format!("xychart\n x-axis [Mon, Tue]\n {rest}")).0;

    let bars = of("y-axis \"Seconds\"\n bar [62, 86]");
    let given = of("y-axis \"Seconds\" 62 --> 86\n bar [62, 86]");
    let line = of("line [62, 86]");
    let either_side = of("bar [-3, 5]");
    let below = of("bar [-5, -3]");

    assert!(bars.contains(&"0".into()) && bars.contains(&"Seconds".into()), "{bars:?}");
    for (axis, what) in [(given, "a range from its least value"), (line, "a line")] {
        assert!(!axis.contains(&"0".into()), "{what}: {axis:?}");
    }
    assert!(either_side.contains(&"0".into()) && either_side.contains(&"5".into()), "{either_side:?}");
    assert!(below.contains(&"0".into()) && below.contains(&"-5".into()), "{below:?}");
}

#[test]
fn a_chart_whose_names_dont_fit_is_drawn_on_its_side() {
    let of = |names: &str| chart(&format!("xychart\n x-axis [{names}]\n bar [3, 2, 1]")).1;
    assert!(!of("Mon, Tue, Wed"));
    let long = "\"worker::git::clones_a_large_repository\"";
    assert!(of(&[long; 3].join(", ")));
    assert!(chart("xychart horizontal\n x-axis [Mon, Tue]\n bar [3, 2]").1, "as its text asks");
}

#[test]
fn a_bar_is_a_tint_of_its_colour_with_a_thin_edge() {
    let copper = look::hex(look::Colors::dark().brand);
    let svg = svg("xychart\n x-axis [Mon]\n bar \"Before\" [2]\n bar \"After\" [1]", &palette()).expect("drawn");
    let tree = usvg::Tree::from_data(&svg, &usvg::Options::default()).expect("SVG");
    let mut found = Vec::new();
    shapes(tree.root(), &mut found);

    let copper = found.into_iter().filter(|shape| shape.0 == copper).collect::<Vec<_>>();
    let tint = (super::palette::TINT * 100.0).round();
    assert_eq!(copper.len(), 2, "a bar, and its key: {copper:?}");
    for (_, fill, edge) in copper {
        assert_eq!((fill, edge), (tint, 1.0));
    }
}

/// The colour of each shape that's filled and edged in one, how much of it fills the shape, and its edge's width.
fn shapes(group: &usvg::Group, found: &mut Vec<(String, f32, f32)>) {
    for node in group.children() {
        match node {
            usvg::Node::Group(group) => shapes(group, found),
            usvg::Node::Path(path) => {
                let (Some(fill), Some(edge)) = (path.fill(), path.stroke()) else { continue };
                let (usvg::Paint::Color(color), true) = (fill.paint(), fill.paint() == edge.paint()) else { continue };
                let hex = format!("#{:02x}{:02x}{:02x}", color.red, color.green, color.blue);
                found.push((hex, (fill.opacity().get() * 100.0).round(), edge.width().get()));
            }
            usvg::Node::Image(_) | usvg::Node::Text(_) => {}
        }
    }
}

#[test]
fn json_takes_the_apps_colours_too() {
    let colors = look::Colors::dark();
    let json = drawn("json\n{ \"port\": 4400 }").expect("drawn").to_lowercase();
    assert!(json.contains(&look::hex(colors.raised)), "boxes filled with the app's raised colour");
}
