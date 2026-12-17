// Continue a desktop chat with a different agent between turns.
use board::prelude::*;
use client_ui::on_boards::AgentMenu;
use transcript::on_boards::Handoff;

fn picker(view: Variant<AgentMenu>) -> Part {
    stack()
        .width(480)
        .pad(Space::Large)
        .fill(Color::pane())
        .ink(Color::text())
        .of([frame("picker", client_ui::on_boards::agent_picker(view.value()))])
}

fn choose() -> Part {
    section("One button, three columns").id("choose").of([
        says("Keep one button below the draft so there’s as much room as before for the other controls. Open all three lists together so the last reply stays in view."),
        each(variants([AgentMenu::ClaudeCode, AgentMenu::Codex, AgentMenu::Antigravity])).draws(picker),
        says("Keep the panel open while the person chooses. Choosing an agent updates Model and Effort. Choosing a model updates Effort."),
        says("Show up to six rows in each column. For longer lists, show the count beside the heading and scroll just that column."),
    ])
}

fn chat(id: &'static str, width: u16, stage: Handoff) -> Part {
    stack()
        .width(width)
        .pad_x(Space::XXLarge)
        .pad_y(Space::Large)
        .fill(Color::pane())
        .ink(Color::text())
        .of([frame(id, transcript::on_boards::agent_change(stage))])
}

fn handoff() -> Part {
    section("The next prompt").id("handoff").of([
        says("Keep the tab, link, draft, attachments and worktree. Changing agents starts no turn. Say what will be shared before the person sends."),
        part("Claude Code to Codex").id("next-prompt").of([chat("before", 680, Handoff::BeforeSending)]),
        part("After the first reply from Codex").id("reply").of([chat("answered", 680, Handoff::Answered)]),
        says("Keep the line in the transcript. Earlier turns still show the agent and model that answered them."),
        part("Codex to Antigravity").id("as-text").of([chat("text", 680, Handoff::AsText)]),
        says("Antigravity receives recent history as text. Codex and Claude Code can receive earlier messages in their original roles. The full transcript stays here even when only part fits."),
    ])
}

fn back() -> Part {
    section("Switch back").id("back").of([
        says("Choose Claude Code again to continue from the latest turn, including work Codex did. Keep Plan mode on across the switch."),
        part("With an unsent draft in Plan mode")
            .id("unsent")
            .of([chat("again", 928, Handoff::BackInPlanMode), screen("plan-mode").id("draft")]),
        says("If the new agent can’t honor Plan mode, leave the chat as it is."),
    ])
}

fn waiting() -> Part {
    section("When switching is unavailable").id("waiting").of([
        says("Only an idle chat can change agents. A turn waiting on an answer is still in progress. The current agent keeps its usual model and effort controls."),
        says("Wait for background work to finish. Let queued prompts run or take them out first so they reach the intended agent. A missing login blocks only that agent."),
        each(variants([AgentMenu::Working, AgentMenu::Queued, AgentMenu::NeedsLogin])).draws(picker),
        says("Check again when the person chooses. If another turn started with the menu open, keep its agent and the draft. Never stop a turn or queue a switch."),
        stack()
            .width(680)
            .of([holder("started", look::banner(BannerKind::Error)).of([words("Couldn’t switch to Codex. Try again when this turn ends.")])]),
    ])
}

pub fn switching_agents() -> Board {
    board("Switch agents in a chat").status(Status::Ready).of([
        says("Plan with one agent and have another pick up the work in the same chat."),
        section("In the composer").id("place").of([
            says("Open the model name below the draft. Choose the agent, model and effort from the same panel."),
            screen("model-picker").id("today"),
        ]),
        choose(),
        handoff(),
        back(),
        waiting(),
    ])
}
