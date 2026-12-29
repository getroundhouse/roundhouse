// One model picker for new workspaces and chats, with a separate way to change one turn.
use board::prelude::*;
use client_ui::model_selection::settings::Example as ModelSettings;
use client_ui::on_boards::{CatalogStudy as Catalog, LevelStudy, ModelLayout as Choice, ModelScene, QueueStudy as Queue};

fn workspace(id: &'static str, layout: Choice) -> Part {
    holder(id, client_ui::on_boards::model_selection(ModelScene::FirstPrompt(layout))).of([scene("new-workspace-written").cut(441, 358, 728, 184)])
}

fn chat(id: &'static str, layout: Choice) -> Part {
    holder(id, client_ui::on_boards::model_selection(ModelScene::Chat(layout))).of([scene("workspace-one-sidebar").cut(0, 0, 800, 860)])
}

fn composer(id: &'static str, layout: Choice) -> Part {
    frame(id, client_ui::on_boards::model_selection(ModelScene::Composer(layout)))
}

fn settings(id: &'static str, layout: ModelSettings) -> Part {
    frame(id, client_ui::on_boards::model_selection(ModelScene::Page(layout)))
}

fn settings_window(id: &'static str, layout: ModelSettings) -> Part {
    holder(id, client_ui::on_boards::model_selection(ModelScene::Settings(layout))).of([scene("settings-models").cut(0, 0, 290, 860)])
}

fn popup(id: &'static str, layout: Choice) -> Part {
    frame(id, client_ui::on_boards::model_selection(ModelScene::Popover(layout)))
}

fn bar(id: &'static str, layout: Choice) -> Part {
    frame(id, client_ui::on_boards::model_selection(ModelScene::Controls(layout)))
}

fn level_meanings() -> Part {
    section("What the five levels mean").id("level-meanings").width(1410).of([
        says("Choose a level by the work you would trust the agent to handle. Even at level 1, the agent needs to use tools and check its answer."),
        stack().of([
            explained("Level 1", "Investigate where something happens and explain it with evidence."),
            explained("Level 2", "Implement a well-specified change with clear acceptance criteria."),
            explained("Level 3", "Own a typical engineering task with some independent judgment."),
            explained("Level 4", "Navigate ambiguity, diagnose difficult problems and make design decisions."),
            explained("Level 5", "Own the most consequential, complex and open-ended work."),
        ]),
    ])
}

fn toolbar() -> Part {
    section("Levels and model").id("controls").of([
        says("Put the current level to the right of the model. Hovering over the number or using a level shortcut expands the track in place. The selected number slides into its position as the track opens to the right. Use the panel motion in both directions. The model button and Send stay in place. Keep the full track in new workspaces and with the picker open. A choice outside the scale collapses to a dash in the center of the same slot, and its track opens from 1 with no number selected. Each number selects the first available agent, model and effort in that level’s priority order. Click the model button to open the picker. Standard speed stays implicit."),
        grid(1).id("speed-labels").fill(Color::pane()).pad(Space::Large).gap(Space::Medium).of([
            part("Standard stays implicit").of([bar("implicit", Choice::Normal)]),
            part("Fast").of([bar("faster", Choice::AtFast)]),
            part("Ultra fast").of([bar("fastest", Choice::AtUltra)]),
        ]),
        grid(2).id("pointers").fill(Color::pane()).pad(Space::Large).gap(Space::Medium).of([
            part("Hover highlights just 7").of([composer("point-level", Choice::PointLevel)]),
            part("Hover highlights the whole model button").of([bar("point-model", Choice::PointModel)]),
        ]),
        grid(2).id("fit").fill(Color::pane()).pad(Space::Large).gap(Space::Medium).of([
            part("Level 3 on a three-level scale").of([bar("three", Choice::Three)]),
            part("Level 4 on a five-level scale").of([bar("short", Choice::Five)]),
            part("Level 6 and a longer effort").of([bar("extra", Choice::Long)]),
            part("A longer model at Fast").of([bar("sonnet", Choice::QuickApplied)]),
        ]),
    ])
}

fn daily() -> Part {
    section("Two ways to change the chat").id("daily").of([
        says("A number edits the composer. If the choice differs from a running turn, name both choices above the draft and show the shortcut for queuing the prompt. Press Command and the number, or Command-J to open the picker. Command-Option-Left and Right step between available levels. Use Control and Alt on Windows and Linux. A later release adds one-turn changes on right-click."),
        grid(2).id("bar").fill(Color::pane()).pad(Space::XXLarge).gap(Space::Large).align(Align::Start).of([
            part("Current level").of([composer("five", Choice::Five)]),
            part("Hover to see all seven levels").of([composer("seven", Choice::PointLevel)]),
            part("Choose 7 to switch to Opus Max").of([composer("picked", Choice::Picked)]),
            part("Choose Opus High and keep level 4").of([composer("chosen", Choice::Applied)]),
            part("A longer effort at Standard").of([composer("long", Choice::Long)]),
            part("A model with no level").of([composer("unranked", Choice::Unranked)]),
            part("Hover from a model with no level").of([composer("point-unranked", Choice::PointUnranked)]),
        ]),
        grid(2).id("new-bars").fill(Color::pane()).pad(Space::XXLarge).gap(Space::Large).align(Align::Start).of([
            part("The same control in a new workspace").of([workspace("wide", Choice::Normal)]),
            part("Select Sonnet Medium at Fast for level 2").of([workspace("wide-fast", Choice::Catalog(Catalog::Quick))]),
        ]),
    ])
}

fn catalog() -> Part {
    section("Search and manual selection").id("catalog-study").of([
        says("Models opens at the current choice. Search for an agent, model and effort in any order. Tab cycles through the results, effort and speed. Escape clears the search first. Return applies the highlighted combination without sending."),
        grid(2).id("catalog-steps").fill(Color::pane()).pad(Space::Large).gap(Space::Large).align(Align::Start).of([
            part("Three agents and six models").of([popup("adjust-small", Choice::Catalog(Catalog::Short))]),
            part("Eight agents and 96 models").of([popup("catalog", Choice::Catalog(Catalog::All))]),
            part("Filter by agent").of([popup("agent-menu", Choice::Catalog(Catalog::Agents))]),
            part("Browse one agent’s models").of([popup("only-codex", Choice::Catalog(Catalog::Codex))]),
            part("Type an effort to narrow the list").of([popup("by-effort", Choice::Catalog(Catalog::Max))]),
            part("Specify the agent too").of([popup("find-exact", Choice::Catalog(Catalog::Exact))]),
            part("Opus with Claude Code").of([popup("find-default", Choice::Catalog(Catalog::Opus))]),
            part("Another agent offers different options for Opus").of([popup("find-agent", Choice::Catalog(Catalog::Copilot))]),
            part("Preview Medium outside the scale").of([popup("find-medium", Choice::Catalog(Catalog::Medium))]),
            part("Offer matches outside the selected agent").of([popup("find-filtered", Choice::Catalog(Catalog::FilteredOut))]),
            part("Offer matches for just the model name").of([popup("find-none", Choice::Catalog(Catalog::NoneFound))]),
            part("Search at 448 points").of([popup("find-narrow", Choice::Catalog(Catalog::Compact))]),
            part("Search by agent at 448 points").of([popup("find-codex", Choice::Catalog(Catalog::AgentName))]),
            part("Pick 4 again to return to Sol High").of([composer("back-to-default", Choice::Normal)]),
            part("Choose Ultra fast and stay at 4").of([popup("speed", Choice::Catalog(Catalog::Speed))]),
            part("Choose a combination outside the scale").of([popup("manual", Choice::Catalog(Catalog::Manual))]),
            part("Reopen an unranked choice directly in Models").of([popup("reopen", Choice::Catalog(Catalog::Reopen))]),
            part("Use Sonnet Medium at Fast").of([popup("quick", Choice::Catalog(Catalog::Quick))]),
            part("Choose a substitute explicitly").of([composer("limit", Choice::Missing)]),
        ]),
    ])
}

fn picker() -> Part {
    section("Browse one level at a time").id("picker-exploration").of([
        says("Open at the current level. Browse level defaults on the left to see the models in order of preference on the right. Models opens at the chat’s current choice even after browsing another level."),
        grid(2).id("picker-steps").fill(Color::pane()).pad(Space::Large).gap(Space::Large).align(Align::Start).of([
            part("Open at 4 with six choices to scroll through").of([popup("split", Choice::Picker)]),
            part("Browse 6 while the chat stays at 4").of([popup("browse-six", Choice::BrowseSix)]),
            part("Reopen after choosing Opus High at 4").of([popup("split-opus", Choice::Alternative)]),
            part("Keep the numbers at 448 points").of([popup("compact", Choice::Compact)]),
        ]),
    ])
}

fn level_examples() -> Part {
    section("Browsing and choosing a model").id("level-order-examples").of([
        says("Click a number in the composer to select the first available model at that level. Click a level in the picker to browse its models. Click a model to use it directly."),
        says("The check stays on the model in the composer. Return applies the highlighted row. Opus follows Claude Code’s configuration. Hover to see the version. Opus 5.5 keeps that exact version. Use the same names in both composers and the queue."),
        grid(2).id("priority-cases").gap(Space::Large).align(Align::Start).of([
            part("Astra is the default and Opus is checked").of([popup("levels-preference", Choice::Levels(LevelStudy::Preference))]),
            part("Gemini checked, Return selects Opus").of([popup("levels-keyboard", Choice::Levels(LevelStudy::Keyboard))]),
            part("Browse 4 while Gemini stays at 5").of([popup("levels-browse", Choice::Levels(LevelStudy::Browse))]),
            part("Astra unavailable, Gemini first available, Opus selected").of([popup("levels-unavailable", Choice::Levels(LevelStudy::Unavailable))]),
            part("A custom scale with longer model names").of([popup("levels-custom", Choice::Levels(LevelStudy::Custom))]),
            part("Opus selected in a narrow chat").of([popup("levels-small", Choice::Levels(LevelStudy::Compact))]),
            part("Opus selected for a new workspace").of([workspace("levels-workspace", Choice::Levels(LevelStudy::Preference))]),
        ]),
    ])
}

fn sending() -> Part {
    section("Later · Hold to preview").id("send").of([
        says("Hold the shortcut keys to preview one turn in the usual colors. Replace the model chevron with a soft copper Once badge. Keep Send in place. Return sends and releasing the keys cancels. Command-Return still queues a prompt."),
        grid(2).id("keys").fill(Color::pane()).pad(Space::XXLarge).gap(Space::Large).align(Align::Start).of([
            part("Return   ·   Send normally").of([composer("normal", Choice::Normal)]),
            part("Hold Control   ·   Highest level").of([composer("strong", Choice::Strong)]),
            part("Hold Option   ·   Fastest for Sol").of([composer("fast", Choice::Fast)]),
            part("Hold both   ·   Fastest for Opus").of([composer("both", Choice::Both)]),
        ]),
        grid(2).id("drafts").fill(Color::pane()).pad(Space::XXLarge).gap(Space::Large).align(Align::Start).of([
            part("Before holding a shortcut").of([composer("long-draft", Choice::LongDraft)]),
            part("Both keys held").of([composer("long-draft-both", Choice::LongDraftBoth)]),
        ]),
        grid(2).id("scope").fill(Color::pane()).pad(Space::XXLarge).gap(Space::Large).of([
            part("Use Sonnet Medium at Fast for the chat").of([composer("keep-sonnet", Choice::QuickApplied)]),
            part("Use Fast for one turn").of([composer("once-sonnet", Choice::QuickOnce)]),
            part("Keep Ultra fast for the chat").of([composer("keep-ultra", Choice::AtUltra)]),
            part("Use Ultra fast for one turn").of([composer("once-ultra", Choice::Fast)]),
        ]),
        grid(2).id("room").fill(Color::pane()).pad(Space::XXLarge).gap(Space::Large).of([
            part("Keep the numbers full size while they fit").of([bar("flex-rest", Choice::Normal)]),
            part("Use the room beside Send for the speed preview").of([bar("flex-speed", Choice::Fast)]),
        ]),
        grid(2).id("pointer").fill(Color::pane()).pad(Space::XXLarge).gap(Space::Large).align(Align::Start).of([
            part("Send normally with one click").of([composer("send-idle", Choice::SendIdle)]),
            part("Hover over Send for shortcuts").of([composer("send-hint", Choice::SendHint)]),
            part("Right-click Send for four choices").of([composer("open-send", Choice::OpenSend)]),
            part("Point at Normally to see the usual choice").of([composer("menu-normal", Choice::MenuNormal)]),
            part("Preview the highest level").of([composer("menu-strong", Choice::MenuStrong)]),
            part("Preview the fastest speed").of([composer("menu-fast", Choice::MenuFast)]),
            part("Point at Both, then click to send").of([composer("menu", Choice::SendMenu)]),
        ]),
        grid(2).id("create-options").fill(Color::pane()).pad(Space::XXLarge).gap(Space::Large).align(Align::Start).of([
            part("Click Send for the usual choice").of([workspace("create-idle", Choice::SendIdle)]),
            part("Hover over Send for shortcuts").of([workspace("create-hint", Choice::SendHint)]),
            part("Right-click Send to choose how to start").of([workspace("create-open", Choice::OpenSend)]),
            part("Use both for the first turn").of([workspace("create-both", Choice::SendMenu)]),
        ]),
    ])
}

fn once() -> Part {
    section("Later · Once lasts one turn").id("duration").of([
        says("Use the temporary model, effort and speed for the turn the prompt starts. They expire when the turn ends, even if the agent is waiting for a review. A later turn on the same task uses the chat’s usual choice."),
        grid(2).id("journey").fill(Color::pane()).pad(Space::XXLarge).gap(Space::Large).align(Align::Start).of([
            part("Send at 7 and Fast for one turn").of([composer("ask", Choice::Both)]),
            part("After that turn ends, follow up at 4").of([composer("back", Choice::FollowUp)]),
        ]),
        says("During Once, steer the active turn with Return. Queue with the model the chat will return to. Choosing another model changes that future choice and leaves the running turn alone."),
        grid(2).id("steer-or-queue").fill(Color::pane()).pad(Space::XXLarge).gap(Space::Large).of([
            part("Return   ·   Steer the current turn").of([composer("steer-once", Choice::SteeringOnce)]),
            part("Hold Command   ·   Preview the queue").of([composer("queue-preview", Choice::QueuePreview)]),
        ]),
        part("The prompt waits for Opus while Astra finishes its turn").of([composer("queued", Choice::Queued(Queue::Single))]),
        part("Each prompt keeps the choice it had when queued").of([composer("queue-wide", Choice::Queued(Queue::Wide))]),
        part("Allow room for the actions on long prompts").of([composer("queue-rest", Choice::Queued(Queue::Rest))]),
    ])
}

fn queued_models() -> Part {
    section("Models in the queue").id("queued-models").of([
        says("Keep each prompt on one line and leave room for its actions. Align level numbers on the right, after the model, effort and speed. A choice outside the scale uses the full width."),
        composer("queue-inline", Choice::Queued(Queue::Inline)),
    ])
}

fn speeds() -> Part {
    section("Manage speeds").id("speeds").of([
        says("Manage speeds opens a page within Models. Set the usual speed per agent and model across all efforts. Changing speed leaves the scale and existing chats alone."),
        grid(2).gap(Space::XLarge).align(Align::Start).of([
            part("Open Model speeds").of([settings("speed-table", ModelSettings::Speed)]),
            part("Use Fast for Sol Medium and Sol High in Codex").of([settings("speed-fast", ModelSettings::SpeedFast)]),
            part("Set speeds in a narrow pane").of([settings("narrow-speeds", ModelSettings::NarrowSpeeds)]),
            part("Find the two faster choices").of([settings("faster-only", ModelSettings::FasterOnly)]),
        ]),
    ])
}

fn connected_agents() -> Part {
    section("Only connected agents").id("connected-agents").of([
        says("Models lists the choices of connected agents, as the pickers do. The first one shown is the default. The others keep their places in the saved order and appear once their agent is connected."),
        grid(2).gap(Space::XLarge).align(Align::Start).of([
            part("With only Claude Code connected").of([settings("only-claude", ModelSettings::OnlyClaude)]),
            part("Before any agent is connected").of([settings("no-agents", ModelSettings::NoAgents)]),
        ]),
    ])
}

fn starting_choice() -> Part {
    section("Starting level").id("starting-level").of([
        says("New workspaces use the first available choice at the saved level. Both composers can still use any available model, including one outside the scale. A manual choice leaves the starting level alone."),
        grid(2).gap(Space::XLarge).align(Align::Start).of([
            part("Start new workspaces at 4").of([settings("start-row", ModelSettings::StartRow)]),
            part("Preview new workspaces on a Mac with only Claude Code").of([settings("start-row-menu", ModelSettings::StartRowMenu)]),
            part("With no destination, show the saved first choices").of([settings("global-menu", ModelSettings::GlobalMenu)]),
            part("No available choice at a level").of([settings("unavailable-start", ModelSettings::UnavailableStart)]),
            part("Start with Sol High at 4").of([workspace("workspace-first", Choice::Five)]),
            part("After changing the default at 4, start with Opus High").of([workspace("workspace-after", Choice::FiveApplied)]),
        ]),
    ])
}

fn defaults() -> Part {
    section("Changing a default").id("defaults").of([
        says("The editor shows the saved order. The starting level menu previews the destination when known. Drag to set priority within a level. The first row is the default. Make default moves a choice to the top. Skip unavailable choices without moving them."),
        grid(2).gap(Space::XLarge).align(Align::Start).of([
            part("Move Neon above Opus, keeping Astra first").of([settings("reordered", ModelSettings::Reordered)]),
            part("Keep Astra first while it’s unavailable").of([settings("unavailable", ModelSettings::Unavailable)]),
            part("Make Opus High the default").of([settings("make-default", ModelSettings::ModelMenu)]),
            part("Opus moves to the top of the custom copy").of([settings("saved", ModelSettings::Saved)]),
        ]),
        says("Existing chats keep their models. Choose the level again in a chat to use the new order."),
        part("Return to Roundhouse and discard the custom scale").of([settings("restore", ModelSettings::Restore)]),
    ])
}

fn scale_settings() -> Part {
    section("Managing the scale").id("manage-scale").of([
        part("Models has its own tab below Agents").of([scene("settings-models")]),
        says("Open Models in Settings to see your saved choices across the hub. Open Manage models from the picker to edit that level. Choose any combination from the catalog. A combination can belong to one level at a time."),
        grid(2).gap(Space::XLarge).align(Align::Start).of([
            part("One choice per level").of([settings("solo", ModelSettings::Solo)]),
            part("Edit 4 while new workspaces follow 3").of([settings("crowded", ModelSettings::Crowded)]),
            part("Add Opus Max at 4").of([settings("add-to-level", ModelSettings::Add)]),
            part("Show which model moves into first place at 2").of([settings("move-default", ModelSettings::Move)]),
            part("No matching models").of([settings("no-match", ModelSettings::NoMatch)]),
            part("Keep saved choices while discovery is unavailable").of([settings("no-catalog", ModelSettings::Empty)]),
            part("Insert, move or remove a level").of([settings("manage-level", ModelSettings::Organize)]),
            part("Insert a new 4 and follow the old 4 to 5").of([settings("insert", ModelSettings::Insert)]),
            part("Choose another starting level before removing 4").of([settings("remove", ModelSettings::Remove)]),
        ]),
        across().gap(Space::XLarge).align(Align::Start).of([
            part("Narrow settings pane").of([settings("narrow-scale", ModelSettings::Narrow)]),
            part("Open one level").of([settings("narrow-level", ModelSettings::NarrowLevel)]),
        ]),
    ])
}

fn context() -> Part {
    section("In the app").id("context").of([
        says("Align the picker with the composer’s left edge. Open above the prompt in chat and below it in a new workspace. Right-click Send to see the model and speed for each action. Point at a row to preview it. Click to send or press Escape to cancel."),
        part("First use with Claude Code").of([workspace("starter", Choice::Starter)]),
        part("Hold both shortcuts for the first turn").of([workspace("workspace-both", Choice::Both)]),
        part("Open from the new workspace composer").of([workspace("workspace-picker", Choice::Picker)]),
        part("Return once to apply the model, then again to create the workspace").of([workspace("workspace-applied", Choice::Applied)]),
        part("Search in the new workspace composer").of([workspace("workspace-search", Choice::Catalog(Catalog::Opus))]),
        part("Right-click Send for the first turn").of([holder("create-window", client_ui::on_boards::model_selection(ModelScene::Workspace(Choice::SendMenu))).of([scene("new-workspace-written")])]),
        part("New workspace with picker open").of([holder("new-window", client_ui::on_boards::model_selection(ModelScene::Workspace(Choice::Picker))).of([scene("new-workspace-written")])]),
        grid(2).gap(Space::XXLarge).align(Align::Start).of([
            part("A narrow chat at level 4").of([chat("chat-normal", Choice::Normal)]),
            part("Point at level 7").of([chat("chat-point-level", Choice::PointLevel)]),
            part("After choosing level 7").of([chat("chat-picked", Choice::Picked)]),
            part("Point at the model").of([chat("chat-over-opus", Choice::OverOpus)]),
            part("Click the model to open the picker").of([chat("chat-open-opus", Choice::OpenOpus)]),
            part("Open the model picker at level 4").of([chat("chat-window", Choice::Picker)]),
            part("Browse 6 while using 4").of([chat("chat-browse", Choice::BrowseSix)]),
            part("Browse all agents").of([chat("chat-catalog", Choice::Catalog(Catalog::All))]),
            part("Open the agent filter").of([chat("chat-agents", Choice::Catalog(Catalog::Agents))]),
            part("Limit the list to Codex").of([chat("chat-codex", Choice::Catalog(Catalog::Codex))]),
            part("No match in Codex").of([chat("chat-filtered", Choice::Catalog(Catalog::FilteredOut))]),
            part("Switch to Opus High").of([chat("chat-applied", Choice::Applied)]),
            part("Reopen with Opus High checked").of([chat("chat-alternative", Choice::Alternative)]),
            part("Find Opus").of([chat("chat-search", Choice::Catalog(Catalog::Opus))]),
            part("Choose a different agent").of([chat("chat-other-agent", Choice::Catalog(Catalog::Copilot))]),
            part("Narrow by effort").of([chat("chat-max", Choice::Catalog(Catalog::Max))]),
            part("Find the exact combination").of([chat("chat-exact", Choice::Catalog(Catalog::Exact))]),
            part("Clear a search with no matches").of([chat("chat-empty", Choice::Catalog(Catalog::NoneFound))]),
            part("Select Sonnet Medium at Fast for level 2").of([chat("chat-quick", Choice::Catalog(Catalog::Quick))]),
            part("Keep Sonnet Medium in this chat").of([chat("chat-quick-applied", Choice::QuickApplied)]),
            part("Set Ultra fast for the chat").of([chat("chat-ultra", Choice::AtUltra)]),
            part("Adjust speed").of([chat("chat-speed", Choice::Catalog(Catalog::Speed))]),
            part("Hold both shortcuts").of([chat("chat-both", Choice::Both)]),
            part("Hover over Send").of([chat("hint-window", Choice::SendHint)]),
            part("Preview from Send").of([chat("send-window", Choice::SendMenu)]),
            part("The queue in chat").of([chat("queue-window", Choice::Queued(Queue::Inline))]),
        ]),
        part("The compact row above the level list").of([settings_window("start-row-window", ModelSettings::StartRow)]),
        part("Open Manage speeds").of([settings_window("speeds-window", ModelSettings::Speed)]),
        part("Choose Fast for Sol").of([settings_window("fast-window", ModelSettings::SpeedFast)]),
        part("Show faster choices").of([settings_window("faster-window", ModelSettings::FasterOnly)]),
        part("Switch the default to Opus High").of([settings_window("saved-window", ModelSettings::Saved)]),
    ])
}

pub fn model_selection() -> Board {
    board("Choosing a model").status(Status::ReadyForReview).of([
        says("New workspaces start at level 4, initially Astra High when available. Choose a level or a specific model for the chat. Each prompt keeps the choice shown at submission. The one-turn overrides are a follow-up. The mockups use example models, speeds and key bindings."),
        level_meanings(),
        toolbar(),
        daily(),
        picker(),
        level_examples(),
        catalog(),
        sending(),
        once(),
        queued_models(),
        context(),
        connected_agents(),
        starting_choice(),
        defaults(),
        scale_settings(),
        speeds(),
        decided(
            "2026-12-27, in a proposal",
            "A · Show only connected agents in Models, with no note about the others. They keep their places in the saved order.",
        )
        .name("Q16 · Model settings with one agent connected"),
        decided(
            "2026-12-27, in a proposal",
            "A · Use Opus 5.6 at Low, Medium, High and Extra high for levels 2 to 5, and leave out Fable and Max effort. Start Claude at Sonnet Medium on level 1, which costs less than High. People can still choose Fable or Max themselves.",
        )
        .name("Claude’s models in the recommended scale"),
        decided(
            "2026-12-27, in a proposal",
            "B · Leave Fable out of the pickers and levels on Claude Pro, where it needs usage credits. A switch in Claude Code settings adds it.",
        )
        .name("Fable on Claude Pro"),
        decided("2026-12-27, in a proposal", "Give Models its own tab in Settings, right below Agents.").name("Where Models lives"),
        decided(
            "2026-12-20, in chat",
            "A · Use Level defaults and In order of preference. Keep the count on the open level, align efforts and put agent and version details under the model. Show First available when a higher preference is unavailable.",
        )
        .name("Q15 · Defaults and choices in the model picker"),
        decided(
            "2026-12-20, in chat",
            "B · Keep the model on the same line so a narrow queue still shows as many prompts. Long text gives way first.",
        )
        .name("Q12 · Models in a narrow queue"),
        decided(
            "2026-12-20, in chat",
            "C · Align numbers only when present. A prompt outside the scale keeps the space a level would take.",
        )
        .name("Q14 · Level placement in the queue"),
        decided(
            "2026-12-20, in Look",
            "B · Expand the level track on the right so the model stays under the pointer and the scale stays on the same line.",
        )
        .name("Level placement in the composer"),
        decided(
            "2026-12-16, in Look",
            "C2 · The dark inset track keeps the levels distinct from the model button within one 28-point control.",
        )
        .name("Q1 · How levels and model fit together"),
        decided(
            "2026-12-16, in chat",
            "B2 · The soft copper Once badge marks a change for one turn, even when only speed changes. The selected level keeps its solid fill.",
        )
        .name("Q2 · How prominent Once should be"),
        decided(
            "2026-12-17, in chat",
            "Keep full-size level buttons while they fit. Narrow them as needed so a long model or preview can share the row with Send.",
        )
        .name("Level spacing in narrow chats"),
        decided(
            "2026-12-17, in chat",
            "Use the left side of the picker for the scale. List each level’s alternatives so a person can choose one directly. This replaces the separate preset list.",
        )
        .name("Q4 · What the picker lists"),
        decided(
            "2026-12-17, in chat",
            "Use A for the scale study. Browse one level at a time so each model has room for the effort and agent. Open the catalog from the picker. Keep individual rows free of adjustment controls.",
        )
        .name("Q6 · Browsing a crowded scale"),
        decided(
            "2026-12-17, in chat",
            "Use the same catalog for manual selection and search, even for a few models. Drop the separate horizontal selector.",
        )
        .name("One catalog for every size"),
        decided(
            "2026-12-17, in Look",
            "A complete choice in Levels takes one click. Models lets you adjust effort and speed before applying.",
        )
        .name("Q5 · Choosing a level alternative"),
        decided(
            "2026-12-17, in Look",
            "Show one result per model and agent so people can compare agents. Typing an effort selects it in that row.",
        )
        .name("Q7 · Search results"),
        decided(
            "2026-12-17, in Look",
            "Keep the current choice visible in the composer while browsing. Return applies the highlighted choice and preserves the draft.",
        )
        .name("Q8 · When the composer changes"),
        decided(
            "2026-12-17, in chat",
            "Line up the picker with the left edge of the composer, on the same side as the model control. Use the compact layout in narrow chats.",
        )
        .name("Picker position"),
        decided(
            "2026-12-17, in chat",
            "Keep levels on the left and details on the right. Put New workspaces under Intelligence levels, above the list.",
        )
        .name("Q3 · Settings layout"),
        decided(
            "2026-12-18, in chat",
            "A · Put each icon beside its name in the level editor’s Agent column. This keeps the drag handles distinct and the list of level defaults easy to scan.",
        )
        .name("Q13 · Agent icons in Settings"),
        decided(
            "2026-12-18, in chat",
            "Each level has one priority order. Drag to reorder it or use Make default to move a choice to the top. The first row stays the default even while unavailable. Use the first available choice when selecting the level.",
        )
        .name("Model priority within a level"),
        decided(
            "2026-12-20, in chat",
            "Keep each chat’s selection when the order changes. Choosing the level again takes one click and lets people decide when to switch.",
        )
        .name("Existing chats"),
        decided(
            "2026-12-17, in chat",
            "Edit the recommended scale directly. The first saved edit creates a custom copy. Confirm before discarding that copy to use Roundhouse levels again. The starting choice and model speeds stay separate.",
        )
        .name("Q10 · Custom levels"),
        decided(
            "2026-12-17, in chat",
            "Save a starting level for new workspaces. Keep the full catalog in both composers. Picking a model directly leaves the starting level alone.",
        )
        .name("Q9 · New workspace default"),
        decided(
            "2026-12-17, in chat",
            "B · Use the same two-line settings row as Agents. Put New workspaces directly above Level defaults. The whole row opens the level menu.",
        )
        .name("Q11 · Starting level placement"),
        decided("2026-12-17, in chat", "Keep the scale visible in the first version. Defer the option to turn it off.").name("Scale visibility"),
        decided(
            "2026-12-17, in chat",
            "When the agent, model and effort match no level, show the choice as usual and leave every number unselected. Speed alone never changes the level.",
        )
        .name("Choices outside the scale"),
        decided(
            "2026-12-21, in a proposal",
            "A · In a chat, collapse to a dash centered in the level’s slot. The control keeps one shape on and off the scale, and copper still marks only a selected level.",
        )
        .name("Q16 · Collapsing without a level"),
        decided(
            "2026-12-17, in chat",
            "Use the same Send button in a chat and a new workspace. Hover to see the four shortcuts. Right-click the same button to compare the choices. Point to preview, click to use the choice or dismiss to keep the draft. This leaves room for all seven numbers in a narrow chat.",
        )
        .name("Sending a prompt"),
        decided(
            "2026-12-17, in chat",
            "Send normally, use the highest level at its usual speed, keep the current model at its fastest speed, or use both. For Both, choose the first available model at the highest level and then its fastest supported speed.",
        )
        .name("Four ways to send"),
        decided(
            "2026-12-17, in chat",
            "Once expires at the end of the next turn, including the first turn in a new workspace. A pause within that turn keeps the choice. Ending the turn to wait for a reply clears it. No checkpoint or manual reset is needed.",
        )
        .name("When Once ends"),
        decided(
            "2026-12-18, in chat",
            "Use the chat’s usual selection for a new queued prompt during Once. Changing the usual selection during the turn determines what the chat returns to.",
        )
        .name("Queuing during Once"),
        decided(
            "2026-12-17, in chat",
            "Describe the five levels by the work the agent can handle so the descriptions still apply when models change. A custom scale can have a different number of levels.",
        )
        .name("What the five levels mean"),
        decided(
            "2026-12-18, in chat",
            "Start new workspaces at level 4 to leave room for unexpected complexity. The five recommended defaults are Sol Medium, Sol Extra high, Astra Medium, Astra High and Astra Extra high.",
        )
        .name("Initial scale and starting level"),
    ])
}
