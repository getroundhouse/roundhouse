// A project on one hub, from the first image through a failed rebuild and its repair.
use board::prelude::*;
use client_ui::on_boards::{Build, ImageChange, ProviderPage, Reason, SettingsPage};

fn settings(id: &'static str, page: SettingsPage) -> Part {
    holder(id, client_ui::on_boards::settings_window(page).on_studio())
        .of([screen("sidebar-on-home").built("studio").cut(0, 0, 289, 80)])
}

fn detail(id: &'static str, page: ProviderPage) -> Part {
    settings(id, SettingsPage::Provider(page))
}

fn chat(id: &'static str, prompt: &'static str, step: &'static str, change: ImageChange) -> Part {
    stack().id(id).width(784).fill(Color::pane()).ink(Color::text()).of([reuse(
        id,
        stack().pad_x(Space::XXLarge).pad_y(Space::XLarge).gap(Space::Large).of([
            frame("prompt", transcript::on_boards::yours(prompt)),
            frame("read", transcript::call_line("read", Lucide::FileText, step)),
            frame("change", client_ui::on_boards::project_image_approval(change, Reason::InReview)),
        ]),
    )])
}

fn start() -> Part {
    section("Choose Linux sandbox").id("start").of([
        says("With Mac Studio selected, open roundhouse. Each workspace has a branch in the repository you choose. The image includes both repositories."),
        says("Linux sandbox is a name on this hub. Microsandbox is its provider type. The list shows the type under a custom name and avoids repeating it when the name is AWS. The two named AWS accounts are examples."),
        across().gap(Space::XXLarge).align(Align::Start).of([
            part("Check the folder names").of([settings("repositories", SettingsPage::Repositories)]),
            part("Open Machine providers").of([settings("provider-list", SettingsPage::ProvidersBeforeSetup)]),
        ]),
    ])
}

fn setup() -> Part {
    section("Start the agent on Linux sandbox").id("prepare").of([
        says("Choose Set up with an agent. Roundhouse prepares the first image without a project script. The agent starts in an ordinary workspace on Linux sandbox, even if there’s no workspace on Local."),
        across().gap(Space::XXLarge).align(Align::Start).of([
            part("Before the first image").of([detail("first", ProviderPage::First)]),
            part("Prepare both repositories").of([detail("preparing", ProviderPage::Image(Build::Preparing))]),
            part("The image the agent starts from").of([detail("plain", ProviderPage::Image(Build::WithoutScript))]),
        ]),
        says("Open for onboarding. Once someone chooses a default provider and adds a project, Roundhouse could start preparing that project’s first image in the background. The first workspace would use the same build. Other providers would wait until needed."),
    ])
}

fn first_script() -> Part {
    section("Add a script from the new workspace").id("script").of([
        says("The agent can try the build on Linux sandbox before proposing a script. Save and rebuild approves this change once, even in Full access. Deny leaves the settings alone. Either way, the first image stays usable."),
        across().gap(Space::XXLarge).align(Align::Start).of([
            part("Review the first script").of([chat(
                "add-script",
                "Set up Linux sandbox so I can test either repository without a long build first.",
                "Read both repositories’ build instructions",
                ImageChange::AddScript,
            )]),
            part("Run the script once from the folder containing both worktrees").of([detail("building", ProviderPage::Image(Build::AddingScript))]),
            part("Two hours later, before a manual rebuild").of([detail("ready", ProviderPage::Image(Build::Ready))]),
        ]),
    ])
}

fn repair() -> Part {
    section("A rebuild fails").id("repair").of([
        says("A new version of signals needs protoc. Rebuild picks up the change and fails. Workspaces can still start. Choose Fix with an agent to share the failed log and the saved script."),
        across().gap(Space::XXLarge).align(Align::Start).of([
            part("Find the missing compiler").of([detail("failed", ProviderPage::Image(Build::RebuildFailed))]),
            part("Approve one new line").of([
                says("Retry reruns the saved script. To install the compiler on future builds, review the agent’s edit. Save and rebuild starts a build with that script.").width(780),
                chat(
                    "approval",
                    "Find out why the rebuild failed and suggest a fix.",
                    "Read the build log and image script",
                    ImageChange::Fix,
                ),
            ]),
        ]),
    ])
}

fn recovery() -> Part {
    section("When the new image takes over").id("recovery").of([
        says("The script is saved immediately. Until the build succeeds, the two-hour-old image stays in use. The new image has a later signals commit and the compiler. Existing workspaces keep their machines."),
        across().gap(Space::XXLarge).align(Align::Start).of([
            part("While the fix builds").of([detail("rebuilding", ProviderPage::Image(Build::Rebuilding))]),
            part("Ready for new workspaces").of([detail("rebuilt", ProviderPage::Image(Build::Rebuilt))]),
            part("Which image is in use").of([detail("history", ProviderPage::History)]),
        ]),
    ])
}

fn history() -> Part {
    section("Use a previous image").id("rollback").of([
        says("Only a successful build whose image is still available can take over. This example changes the image new workspaces copy. It keeps the script for future builds and leaves existing workspaces alone."),
        across().gap(Space::XXLarge).align(Align::Start).of([
            part("Check what will change").of([detail("confirm", ProviderPage::ConfirmRollback)]),
            part("The older image is in use").of([detail("rolled-back", ProviderPage::RolledBack)]),
        ]),
    ])
}

fn edits() -> Part {
    section("Change the script by hand").id("manual").of([
        says("The log shows what ran. Type in the editor to change the next build. Here the new line installs protoc. Discard restores the saved script. Save and rebuild starts the same build as the approved fix."),
        part("With an unsaved edit").of([detail("editing", ProviderPage::Image(Build::Editing))]),
    ])
}

fn tabs() -> Part {
    question("Q1", "Where does build history belong?").options(Arrange::Across).of([
        says("You’re watching a rebuild. You want to compare it with a previous build or roll back to an image you kept."),
        option("tab", "Beside Base image").of([
            detail("history-tab", ProviderPage::Image(Build::Rebuilding)),
            cost("You can switch between the current build and past builds. Workspace scripts sit one tab farther from the image script."),
        ]),
        option("action", "A separate action").of([
            detail("history-action", ProviderPage::HistoryAction),
            cost("The two kinds of script sit together. Opening history needs a separate view with a way back."),
        ]),
        recommend(
            "tab",
            "History is where you inspect failures and choose the image for new workspaces. Keep it next to the build you’re watching.",
        ),
    ])
}

fn preparation_failure() -> Part {
    section("If the agent can’t start").id("initial-failure").of([
        says("This project couldn’t clone signals. A provider might also lack permission to create a machine. Show which step failed and where to fix it. If a workspace elsewhere in the project works, an agent there can help diagnose the failure."),
        part("Check repository access and retry").of([detail("access", ProviderPage::Image(Build::PreparationFailed))]),
    ])
}

fn failures() -> Part {
    section("If a script comes before the first workspace").id("failures").of([
        says("An existing chat on Local can propose a script before Linux sandbox has an image. If that first build fails, the same chat can help repair it. A new workspace on Linux sandbox still has to wait."),
        across().gap(Space::XXLarge).align(Align::Start).of([
            part("Start from an existing project chat").of([chat(
                "setup",
                "Set up Linux sandbox so I can test either repository without a long build first.",
                "Read both repositories’ build instructions",
                ImageChange::SetUp,
            )]),
            part("No image to fall back on").of([detail("blocked", ProviderPage::Image(Build::FirstFailed))]),
            part("Ask in a chat on Local").of([chat(
                "first-fix",
                "The first build on Linux sandbox failed. Can you fix it?",
                "Read the build log and the saved script",
                ImageChange::FixFirst,
            )]),
        ]),
        across().id("impact").gap(Space::XXLarge).align(Align::Start).of([
            frame("first-error", client_ui::on_boards::provider_page(ProviderPage::Image(Build::FirstFailed))),
            frame("later-error", client_ui::on_boards::provider_page(ProviderPage::Image(Build::RebuildFailed))),
        ]),
    ])
}

pub fn project_providers() -> Board {
    board("A project’s providers").status(Status::Exploring).of([
        says("One project on Mac Studio uses Linux sandbox to prepare roundhouse and signals together. Follow the first build, then a rebuild that fails and the change that fixes it."),
        start(),
        setup(),
        first_script(),
        repair(),
        recovery(),
        history(),
        edits(),
        tabs(),
        preparation_failure(),
        failures(),
        section("What runs for each workspace").id("workspace").of([
            says("The size here is the workspace default. A future workspace could start with 4 GiB for a small task or 10 GiB for a heavy build, using the same image where the provider supports it."),
            says("Workspace scripts run in the chosen repository. On Local, workspaces use the tools installed on Mac Studio. There is no image to build there."),
            across().gap(Space::XXLarge).align(Align::Start).of([
                part("Linux sandbox").of([detail("scripts", ProviderPage::Scripts)]),
                part("Local on Mac Studio").of([detail("local", ProviderPage::Local)]),
            ]),
        ]),
    ])
}
