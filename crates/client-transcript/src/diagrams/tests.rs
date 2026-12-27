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
    assert_eq!(after("flowchart LR\n  classDef hot fill:#fff\n"), "Line 4: Unterminated node label (missing `]`)");
    assert_eq!(not_drawn("This is just words."), "No Mermaid diagram type detected");
    assert_eq!(not_drawn(""), "No Mermaid diagram type detected", "nothing");
    assert_eq!(not_drawn("wardley-beta\n title Kept"), "Roundhouse doesn't draw wardley diagrams");
    let long = format!("flowchart LR\n{}", "  A --> B\n".repeat(7000));
    assert_eq!(not_drawn(&long), "Too long to draw", "too long to start");
}

fn tree(svg: &str) -> usvg::Tree {
    let options = usvg::Options { fontdb: image_view::system_fonts(), ..usvg::Options::default() };
    usvg::Tree::from_str(svg, &options).expect("SVG")
}

#[test]
fn inline_and_class_fills_tint_the_shape_its_edge_and_its_words_together() {
    let text = "flowchart LR
        A[Start] --> B[Ready] --> C[(Store)] --> D{Retry} --> E((Wait)) --> F[Stop]
        style B fill:#d4edda,color:#155724,stroke:#123456,stroke-width:3px
        classDef data fill:rgb(100\\,41\\,188),color:white,stroke:blue
        class C data
        style D fill:#f8d7da
        style E fill:gold !important
        style F fill:rgb(255, 243, 205),color:#856404";
    let svg = drawn(text).expect("drawn");
    let rendered = tree(&svg).to_string(&usvg::WriteOptions { preserve_text: true, ..usvg::WriteOptions::default() });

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

#[test]
fn every_kind_that_takes_an_agents_colours_tints_them() {
    let colors = look::Colors::dark();
    let tint = look::Tint::on(gpui_kit::rgb(0xe3_f2fd).into(), colors.pane);
    let tint = look::hex(colors.pane.blend(tint.fill)).to_uppercase();
    let pale = "fill:#e3f2fd,stroke:#1565c0,color:#0d2b45";
    for text in [
        "agentflow LR\n a[\"Ask\"]\n b[\"Read\"]\n class a pale",
        "block\n a[\"Ask\"]\n b[\"Read\"]\n class a pale",
        "classDiagram\n class a:::pale\n class b",
        "erDiagram\n a:::pale ||--o{ b : has",
        "stateDiagram-v2\n a --> b\n class a pale",
        "swimlane-beta LR\n subgraph You\n a[Ask]\n b[Read]\n end\n class a pale",
        "treemap-beta\n\"App\"\n \"text\": 48:::pale",
        "usecase-beta\na(\"Ask\")\nb(\"Read\")\nclass a pale",
    ] {
        let classed = drawn(&format!("{text}\nclassDef pale {pale};")).expect(text).to_uppercase();
        assert!(classed.contains(&tint) && !classed.contains("#E3F2FD"), "{text}");
    }
    for (text, styled) in [
        ("block\n a[\"Ask\"]", "a"),
        ("classDiagram\n class a", "a"),
        ("requirementDiagram\n element a {\n type: crate\n }", "a"),
        ("venn-beta\n set a[\"Ask\"]\n set b[\"Read\"]\n union a,b[\"Both\"]", "a,b"),
    ] {
        let styled = drawn(&format!("{text}\n style {styled} {pale}")).expect(text).to_uppercase();
        assert!(styled.contains(&tint) && !styled.contains("#E3F2FD"), "{text}");
    }
    for styles in [
        "$fontColor=\"#0d2b45\", $bgColor=\"#e3f2fd\"",
        "\"#e3f2fd\", \"#0d2b45\", \"#1565c0\"",
        "\"rgb(227, 242, 253)\", \"#0d2b45\"",
    ] {
        let c4 = format!("C4Context\n System(a, \"Hub\")\n UpdateElementStyle(a, {styles})");
        let c4 = drawn(&c4).expect(styles).to_uppercase();
        let raw = ["#E3F2FD", "RGB(227", "#0D2B45", "#1565C0"].into_iter().find(|raw| c4.contains(raw));
        assert!(c4.contains(&tint) && raw.is_none(), "{styles}");
    }
}

fn words(group: &usvg::Group, found: &mut Vec<usvg::Text>) {
    for node in group.children() {
        match node {
            usvg::Node::Group(group) => words(group, found),
            usvg::Node::Text(text) => found.push(usvg::Text::clone(text)),
            usvg::Node::Path(_) | usvg::Node::Image(_) => {}
        }
    }
}

#[test]
fn a_colour_given_alone_can_be_read_on_the_pane() {
    let ink = look::Tint::on(gpui_kit::rgb(0x15_65c0).into(), look::Colors::dark().pane).text;
    let ink = look::hex(ink).to_uppercase();
    for text in [
        "flowchart LR\n a -->|asks| b\n linkStyle 0 fill:none,stroke:#1565c0,color:#1565c0",
        "flowchart LR\n a:::plain\n classDef plain fill:none,stroke:none,color:#1565c0",
        "quadrantChart\n Search: [0.2, 0.6] radius: 12, color: #1565c0",
        "quadrantChart\n Search:::big: [0.2, 0.6]\n classDef big color: #1565c0, radius: 12",
        "C4Context\n Person(a, \"You\")\n System(b, \"Hub\")\n Rel(a, b, \"Asks\")
         UpdateRelStyle(a, b, $textColor=\"#1565c0\", $lineColor=\"#1565c0\", $offsetY=\"5\")",
        "C4Context\n Person(a, \"You\")\n System(b, \"Hub\")\n Rel(a, b, \"Asks\")
         UpdateRelStyle(a, b, \"#1565c0\", \"#1565c0\", \"-40\", \"60\")",
    ] {
        let drawn = drawn(text).expect(text).to_uppercase();
        assert!(drawn.contains(&ink) && !drawn.contains("#1565C0"), "{text}");
    }
}

#[test]
fn a_part_of_a_sequence_diagram_has_a_ground_of_the_colour_it_gives() {
    let around = |ground: &str| {
        let text = format!("sequenceDiagram\n {ground}\n participant a\n end\n a->>a: box red, or rect blue");
        drawn(&text).expect(ground)
    };
    let ground = around("box LightBlue Client");
    assert_eq!(around("box rgb(173, 216, 230) Client"), ground);
    assert!(ground.contains(">Client<") && !ground.to_lowercase().contains("lightblue"));
    assert!(ground.contains("box red, or rect blue"));
    assert!(around("box Blue team").contains(">team<"));
    assert!(around("box Our team").contains(">Our team<"));

    let part = drawn("sequenceDiagram\n rect rgb(173, 216, 230)\n a->>b: Ask\n end").expect("a part");
    let fill = |svg: &str| svg.split("fill=\"rgb(").nth(1).and_then(|fill| fill.split('"').next()).map(String::from);
    assert_eq!(fill(&part), fill(&ground));
    assert!(fill(&part).is_some_and(|fill| fill != "173, 216, 230)"));
}

#[test]
fn a_databases_words_are_under_its_lid_and_the_rest_are_in_the_middle() {
    let below = |shape: &str| {
        let drawing = drawn(&format!("block\n columns 2\n a[\"Orders\"] b{shape}")).expect(shape);
        let mut found = Vec::new();
        words(tree(&drawing).root(), &mut found);
        let middle = |text: &usvg::Text| text.abs_bounding_box().y() + text.abs_bounding_box().height() / 2.0;
        middle(&found[1]) - middle(&found[0])
    };
    assert!((below("[(\"Orders\")]") - 7.0).abs() < 0.1);
    for shape in [
        "(\"Orders\")",
        "([\"Orders\"])",
        "[[\"Orders\"]]",
        "((\"Orders\"))",
        "(((\"Orders\")))",
        ">\"Orders\"]",
        "{\"Orders\"}",
        "{{\"Orders\"}}",
        "[/\"Orders\"/]",
        "[\\\"Orders\"\\]",
        "[/\"Orders\"\\]",
        "[\\\"Orders\"/]",
        "<[\"Orders\"]>(right)",
    ] {
        assert!(below(shape).abs() < 0.1, "{shape}");
    }
}

#[test]
fn a_blocks_edge_isnt_drawn_round_its_words() {
    let svg = drawn("block\n a[\"Ask\"]\n class a pale\n classDef pale fill:#e3f2fd,stroke:#1565c0").expect("drawn");
    let mut found = Vec::new();
    words(tree(&svg).root(), &mut found);
    let edged =
        |text: &usvg::Text| text.chunks().iter().flat_map(usvg::TextChunk::spans).any(|span| span.stroke().is_some());
    assert!(!found.is_empty() && !found.iter().any(edged));
}

#[test]
fn a_radar_charts_long_names_fit_beside_it() {
    let names = "a[\"Speed\"], b[\"Works with other editors\"], c[\"Size\"], d[\"Keeps your place in a file\"]";
    let tree = tree(&drawn(&format!("radar-beta\n axis {names}\n curve x{{1, 2, 3, 4}}")).expect("drawn"));
    let mut found = Vec::new();
    words(tree.root(), &mut found);
    assert!(found.len() >= 4, "its names");
    for name in found {
        let at = name.abs_bounding_box();
        assert!(at.left() >= 0.0 && at.right() <= tree.size().width(), "{at:?} in {:?}", tree.size());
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
