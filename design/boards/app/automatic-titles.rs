use board::prelude::*;

fn setting() -> Part {
    section("When titles change").id("setting").of([
        says("In Settings, open General under Hub settings. First prompt only is the default. The first title names both the workspace and the chat."),
        scene("settings-hub-general").window().id("general"),
        says("Keep up to date follows the work from the next turn. Switching back leaves current titles in place."),
        scene("settings-hub-title-updates").window().id("updates"),
    ])
}

fn progress() -> Part {
    section("Does the subject change?").id("progress").of([
        says("Name the work afresh, then compare. Keep the current title when both say as much."),
        stack().width(1024).of([
            explained("1   Fix sign-in", "“Can you fix sign-in?” The first title can only be as specific as the request."),
            explained(
                "2   Sign-in link expiry",
                "The agent finds that links expire too soon. Keep sign-in in the title so the cause makes sense on its own.",
            ),
            explained("3   Sign-in link expiry", "“Run the tests and open a PR.” Both are steps in the same fix. Keep both titles."),
            explained("4   Export CSV", "“Sign-in is done. Now add CSV export.” The tab changes first and the workspace catches up."),
        ]),
        says("Use two to six words in sentence case. Lead with the subject or a verb that distinguishes tasks, as in “Import CSV” and “Export CSV”. Leave out private details.").width(1024),
    ])
}

fn phases() -> Part {
    section("One effort across phases").id("phases").of([
        says("“Faster CI” works throughout. The workspace and main chat can also follow these phases. A delegated chat keeps its own task in its tab."),
        stack().width(1024).of([
            explained("Sub-minute CI feasibility", "One chat investigates whether the target is possible."),
            explained("Sub-minute CI plan", "The main chat opens “Board test speed” to profile the board tests."),
            explained("Sub-minute CI speedups", "The second chat narrows its task to “Layout profiling”. The workspace keeps the CI goal."),
        ]),
    ])
}

fn scope() -> Part {
    section("What ties the chats together?").id("scope").of([
        says("Use who started each chat to tell a supporting task from a new goal. If the connection is unclear, keep the workspace title."),
        stack().width(1024).of([
            explained(
                "Export CSV",
                "The export chat opens “CSV quoting tests” to check fields containing commas. Both chats serve the export goal.",
            ),
            explained("Import and export CSV", "You open “Import CSV” yourself. The workspace title can broaden to cover both goals."),
            explained("Data exchange", "You name the workspace. It keeps your exact words even as the two chat titles change."),
        ]),
        says("Summaries can reveal a connection the titles leave out. “CSV quoting tests” and “Column order” suggest “CSV tools”. If both summaries mention exporting contacts, “Contact CSV export” fits better.").width(1024),
    ])
}

fn turns() -> Part {
    section("What the title model sees").id("turns").of([
        says("Treat the inputs as data. Use no tools. Return a new title or null to keep it. A check never adds a turn, delays a prompt or marks a chat unread."),
        stack().width(1024).of([
            explained(
                "First prompt",
                "Both settings use the same level 1 check for the chat’s agent. Use the prompt, images and any GitHub issue headline. Save the title and the first summary together.",
            ),
            explained(
                "Delegated work",
                "An agent can supply an initial title instead of a model call. For a new workspace the title names both the workspace and its first chat. For a new chat alone it names just that tab. The title can still update.",
            ),
            explained(
                "Each completed turn",
                "Use the first available level 1 choice for the agent that answered. If none is available, keep the title. Leave the chat’s model alone.",
            ),
            explained(
                "Recent work",
                "Send the current title and up to five recent requests paired with final replies, even across agent switches. Give the newest pair the most space. Leave out tool output.",
            ),
            explained(
                "Assignment",
                "Keep one summary per chat, even when the title stays. Save the responsibility, goal, current step and up to two earlier assignments. Record which agent wrote each summary.",
            ),
            explained(
                "Workspace",
                "Use the first available level 1 choice. Consider generated titles and who started each chat. Include a goal only if that agent wrote the latest summary and still handles the chat. Omit transcripts and manual titles.",
            ),
        ]),
    ])
}

fn triggers() -> Part {
    section("Ten chats finish").id("triggers").of([
        says("Only a new or changed generated chat title schedules a workspace check. Skip the first title already shared with the workspace."),
        stack().width(1024).of([
            explained(
                "Ten unchanged titles",
                "Skip the workspace check even if a summary has changed. Also skip a batch if all changes were undone.",
            ),
            explained("Ten changes in ten seconds", "One check considers all ten together, 15 seconds from the first change."),
            explained(
                "Another change comes in",
                "Keep one pending check. Use the latest titles when it runs. Start checks at least two minutes apart.",
            ),
        ]),
        says("Ignore late answers after inputs change or someone renames or regenerates a title. Switching back to First prompt only cancels later checks and lets the first check finish. Progress messages and tool calls never trigger checks.").width(1024),
    ])
}

fn placement() -> Part {
    section("Where titles appear").id("placement").of([
        says("The workspace title appears in the sidebar and header. The chat title changes in its tab. The directory and branch keep their names."),
        scene("titles-in-the-sidebar").window().id("desktop"),
        across().gap(Space::XXLarge).align(Align::Start).of([
            part("Keep a workspace title").of([scene("workspace-menu").id("workspace-menu").cut(0, 248, 314, 287)]),
            part("Keep a chat title").of([scene("chat-menu").id("chat-menu")]),
        ]),
        says("Right-click the row or tab and choose Rename… to keep a title, even if you save the same words. Regenerate title asks for a fresh workspace title, which can update again.").width(1024),
    ])
}

pub fn automatic_titles() -> Board {
    board("Automatic titles").status(Status::Ready).of([
        says("Keep the subject as the work becomes clearer. Change it when the work moves on."),
        setting(),
        progress(),
        phases(),
        scope(),
        turns(),
        triggers(),
        placement(),
    ])
}
