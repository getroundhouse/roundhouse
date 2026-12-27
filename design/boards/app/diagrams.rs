// Every kind of Mermaid diagram the app draws in a reply, from one theme made of the app's colours.
use board::prelude::*;

fn drawn(id: &str, name: &str, text: &'static str) -> Part {
    part(name).of([frame(id, client_transcript::still_diagram(text))])
}

fn charts() -> Part {
    section("Charts").id("charts").of([
        says("Bars stand on zero unless the chart gives a range. A chart whose names don’t fit side by side is drawn on its side."),
        grid(2).gap(Space::XXLarge).of([
            drawn(
                "bars",
                "Bars",
                r#"xychart
  title "Test time by day"
  x-axis [Mon, Tue, Wed, Thu, Fri]
  y-axis "Seconds"
  bar [62, 67, 61, 104, 86]"#,
            ),
            drawn(
                "side-by-side",
                "Bars side by side",
                r#"xychart
  title "Tests by platform"
  x-axis [Mac, Linux, Windows]
  y-axis "Seconds"
  bar "Before" [67, 41, 118]
  bar "After" [61, 39, 96]"#,
            ),
            drawn(
                "on-its-side",
                "Long names",
                r#"xychart
  title "Slowest tests this week"
  x-axis ["gallery::every_screen_looks_as_approved", "worker::git::clones_a_large_repository", "hub::restart::keeps_what_was_sent", "desktop::terminal::keeps_its_place", "client_core::sync::catches_up", "speech::reads_a_long_reply"]
  y-axis "Seconds"
  bar [9.8, 8.1, 7.7, 6.2, 5.9, 4.4]"#,
            ),
            drawn(
                "below-zero",
                "Below zero",
                r#"xychart
  title "Change in size by crate"
  x-axis [hub, worker, desktop, text, images]
  y-axis "MB"
  bar [-1.2, 0.4, -0.3, 2.1, 7.3]"#,
            ),
            drawn(
                "lines",
                "Lines",
                r#"xychart-beta
  title "Hub memory over a day"
  x-axis [00, 03, 06, 09, 12, 15, 18, 21]
  y-axis "MB" 0 --> 400
  line "Hub" [180, 182, 181, 240, 310, 295, 260, 210]
  line "Worker" [120, 121, 120, 150, 171, 168, 160, 140]"#,
            ),
            drawn(
                "bars-and-line",
                "Bars with a line",
                r#"xychart-beta
  title "Merged pull requests"
  x-axis [Mon, Tue, Wed, Thu, Fri, Sat, Sun]
  y-axis "Merged"
  bar "Merged" [14, 22, 19, 31, 27, 9, 6]
  line "Average" [14, 18, 18, 22, 23, 20, 18]"#,
            ),
        ]),
    ])
}

fn amounts() -> Part {
    section("Amounts and groups").id("amounts").of([
        says("Colour says which is which. A Sankey’s flows are all one grey, so only its ends are coloured."),
        grid(2).gap(Space::XXLarge).of([
            drawn(
                "sankey",
                "Sankey",
                "sankey-beta
Input,Cached,620
Input,New,140
Output,Replies,45
Output,Tool calls,80
Output,Thinking,95
Cached,Claude,410
Cached,Codex,210
New,Claude,85
New,Codex,55
Replies,Claude,28
Replies,Codex,17
Tool calls,Claude,52
Tool calls,Codex,28
Thinking,Claude,60
Thinking,Codex,35",
            ),
            drawn(
                "treemap",
                "Treemap",
                r#"treemap-beta
"App"
  "text": 48
  "images": 18
  "desktop": 41
"Hub"
  "store": 22
  "session": 30
"Worker"
  "agents": 25
  "terminal": 12"#,
            ),
            drawn(
                "pie",
                "Pie",
                r#"pie title Why runs failed
  "Time limit" : 11
  "Flaky test" : 5
  "Real failure" : 2"#,
            ),
            drawn(
                "quadrant",
                "Quadrants",
                "quadrantChart
  title What to build next
  x-axis Low effort --> High effort
  y-axis Low value --> High value
  quadrant-1 Plan it
  quadrant-2 Do it now
  quadrant-3 Drop it
  quadrant-4 Think again
  Whole-word search: [0.2, 0.62]
  Bar charts: [0.25, 0.8] color: #1565c0
  Live pages: [0.85, 0.9]
  Custom icons: [0.15, 0.25]
  Printed reports: [0.6, 0.12]",
            ),
            drawn(
                "radar",
                "Radar",
                r#"radar-beta
  title Choosing a layout engine
  axis speed["Speed"], look["Looks"], size["Size"], fit["Fits the width"], kinds["Kinds of diagram"]
  curve a["Before"]{70, 55, 80, 20, 60}
  curve b["After"]{75, 85, 75, 90, 85}
  max 100"#,
            ),
            drawn(
                "venn",
                "Venn",
                r#"venn-beta
  title Who runs where
  set A["Desktop"]
  set B["Phone"]
  union A,B["Transcript"]"#,
            ),
        ]),
    ])
}

fn steps() -> Part {
    section("Steps and time").id("steps").of([
        says("An agent can pick colours. Boxes and backgrounds become dark tints of them. Lines, dots and words become lighter, so they can be read."),
        grid(2).gap(Space::XXLarge).of([
            drawn(
                "flowchart",
                "Flowchart",
                "flowchart LR
  A[Open a workspace] --> B{Needs setup?}
  B -->|Yes| C[Run the setup script]
  B -->|No| D[Start the agent]
  C --> D
  subgraph Worker
    C
    D
  end
  D --> E[(Store)]",
            ),
            drawn(
                "sequence",
                "Sequence",
                "sequenceDiagram
  participant App
  participant Hub
  participant Worker
  rect rgb(227, 242, 253)
    App->>Hub: Send a prompt
    Hub->>Worker: Start a turn
  end
  loop Until done
    Worker-->>Hub: Event
    Hub-->>App: Event
  end
  Note over Hub: Kept in the store",
            ),
            drawn(
                "state",
                "States",
                "stateDiagram-v2
  [*] --> Idle
  Idle --> Running : prompt
  Running --> Waiting : needs approval
  Waiting --> Running : approved
  Running --> Idle : done",
            ),
            drawn(
                "swimlane",
                "Swimlanes",
                "swimlane-beta LR
  subgraph You
    ask[Ask for a change]
    ok[Approve]
  end
  subgraph Agent
    build[Build it]
    pr[Open a PR]
  end
  subgraph CI
    test[Run tests]
  end
  ask --> build --> pr --> test
  test -->|Failed| build
  test -->|Passed| ok",
            ),
            drawn(
                "agent-flow",
                "Agent flow",
                r#"agentflow LR
  flow reviewer["Review agent"]
    changes["Gather changes"]@{ shape: input }
    analyse["Read the diff"]@{ shape: task }
    lint["cargo clippy"]@{ shape: tool }
    ok["Clean?"]@{ shape: decision }
    changes --> analyse --> lint --> ok
  end"#,
            ),
            drawn(
                "events",
                "Event modelling",
                "eventmodeling

tf 01 ui Composer
tf 02 cmd SendPrompt { text: string }
tf 03 evt PromptSent { text: string }
tf 04 rmo Transcript",
            ),
            drawn(
                "journey",
                "Journey",
                "journey
  title Reviewing a change
  section Read
    Open the diff: 4: You
    Read it: 3: You
  section Decide
    Approve: 5: You",
            ),
            drawn(
                "gantt",
                "Gantt",
                "gantt
  title Release
  dateFormat YYYY-MM-DD
  section Build
  Package :done, p, 2026-12-01, 3d
  Sign :active, s, after p, 2d
  section Ship
  Edge :e, after s, 4d
  Stable :crit, after e, 2d",
            ),
            drawn(
                "timeline",
                "Timeline",
                "timeline
  title Releases
  2026-10 : Diagrams
  2026-11 : Speech : Phones
  2026-12 : New layout",
            ),
            drawn(
                "git-graph",
                "Git graph",
                r#"gitGraph
  commit
  branch feature
  commit
  commit
  checkout main
  commit
  merge feature
  commit tag: "v1.2""#,
            ),
            drawn(
                "kanban",
                "Kanban",
                "kanban
  todo[To do]
    a[Whole-word search]
    b[Live pages in replies]
  doing[In progress]
    c[Faster search]
  done[Done]
    d[New diagram layout]
    e[Update the compiler]",
            ),
        ]),
    ])
}

fn systems() -> Part {
    section("Systems").id("systems").of([
        says("What a system is made of and how its parts are joined."),
        grid(2).gap(Space::XXLarge).of([
            drawn(
                "architecture",
                "Architecture",
                "architecture-beta
  group mac(cloud)[Your machine]
  service app(internet)[App]
  service hub(server)[Hub] in mac
  service store(database)[Store] in mac
  service work(disk)[Worktree] in mac
  app:R --> L:hub
  hub:R --> L:store
  hub:B --> T:work",
            ),
            drawn(
                "c4",
                "C4",
                r##"C4Container
  title How a chat runs
  Person(dev, "Developer", "Runs several agents")
  System_Boundary(rh, "Roundhouse") {
    Container(app, "App", "Rust, GPUI", "Shows workspaces and chats")
    Container(hub, "Hub", "Rust", "Keeps chats, starts work")
    Container(worker, "Worker", "Rust", "Runs agents in a worktree")
    ContainerDb(db, "Store", "SQLite", "Every chat")
  }
  System_Ext(gh, "GitHub", "Pull requests")
  Rel(dev, app, "Uses")
  Rel(app, hub, "Asks")
  Rel(hub, worker, "Sends work")
  Rel(hub, db, "Writes")
  Rel(hub, gh, "Reads")
  UpdateElementStyle(db, $bgColor="#e3f2fd", $fontColor="#0d2b45", $borderColor="#1565c0")
  UpdateRelStyle(hub, db, $textColor="blue", $lineColor="blue")"##,
            ),
            drawn(
                "block",
                "Blocks",
                r#"block-beta
  columns 3
  app["App"]:3
  hub["Hub"] store[("Saved workspaces")] mail["GitHub"]
  space:3
  worker["Worker"]:2 agent["Agent"]
  hub --> worker
  hub --> store
  worker --> agent
  style store fill:#e3f2fd,stroke:#1565c0,color:#0d2b45"#,
            ),
            drawn(
                "use-case",
                "Use cases",
                r#"usecase-beta
direction LR
actor Developer("Developer")
actor Reviewer("Reviewer")
systemBoundary "Roundhouse"
  Start("Start a workspace")
  Review("Review a diff")
  Merge("Merge")
end
Developer --> Start
Developer --> Merge
Reviewer --> Review
Review --> Merge"#,
            ),
            drawn(
                "class",
                "Classes",
                r#"classDiagram
  class Workspace {
    +String name
    +archive()
  }
  class Chat {
    +prompt(text)
  }
  Workspace "1" --> "*" Chat : holds"#,
            ),
            drawn(
                "entities",
                "Entities",
                "erDiagram
  PROJECT ||--o{ WORKSPACE : has
  WORKSPACE ||--o{ CHAT : has
  WORKSPACE { string name
    string branch }",
            ),
            drawn(
                "requirement",
                "Requirements",
                r#"requirementDiagram
  requirement fast {
    id: 1
    text: Opens a chat in 100 ms
    risk: high
    verifymethod: test
  }
  functionalRequirement offline {
    id: 2
    text: Shows chats offline
    risk: medium
    verifymethod: inspection
  }
  element cache {
    type: crate
    docref: "client-core"
  }
  cache - satisfies -> fast
  cache - satisfies -> offline"#,
            ),
        ]),
    ])
}

fn structure() -> Part {
    section("Structure").id("structure").of([
        says("How something is written or divided up."),
        grid(2).gap(Space::XXLarge).of([
            drawn(
                "json",
                "JSON",
                r#"json
{ "workspace": "plum", "agent": { "name": "Claude", "effort": "high" }, "chats": [ { "title": "Updates", "open": true }, { "title": "Review", "open": false } ], "port": 4400 }"#,
            ),
            drawn(
                "yaml",
                "YAML",
                "yaml
name: CI
on:
  push:
    branches: [main]
jobs:
  checks:
    runs-on: linux
    timeout-minutes: 30",
            ),
            drawn(
                "file-tree",
                "File tree",
                r#"treeView-beta
  "roundhouse"
    "apps"
      "desktop"
      "mobile-ios"
    "crates"
      "hub"
      "client-transcript"
    "docs""#,
            ),
            drawn(
                "packet",
                "Packet",
                r#"packet-beta
  title Frame header
  0-7: "Version"
  8-15: "Kind"
  16-31: "Length"
  32-63: "Session"
  64-95: "Sequence""#,
            ),
            drawn(
                "railroad",
                "Railroad",
                r#"railroad-ebnf-beta
title "A number"

number = [ "-" ] , digit , { digit } , [ "." , digit , { digit } ] ;
digit = "0" | "1" | "2" | "3" ;"#,
            ),
            drawn(
                "fishbone",
                "Fishbone",
                "ishikawa-beta
  Slow tests on the Mac
    Machine
      Two jobs at once
      Cold cache
    Code
      Real Chrome
      Draws the app
    Process
      New compiler
      Full rebuild",
            ),
            drawn(
                "mind-map",
                "Mind map",
                "mindmap
  root((Release))
    Build
      Mac
      Windows
    Test
      Galleries
    Ship",
            ),
        ]),
    ])
}

pub fn diagrams() -> Board {
    board("Diagrams").status(Status::Ready).of([
        says("The kinds of diagram an agent can draw in a reply by writing Mermaid. Each takes the app’s colours and font."),
        charts(),
        amounts(),
        steps(),
        systems(),
        structure(),
    ])
}
