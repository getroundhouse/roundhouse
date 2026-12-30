use board::prelude::*;

fn example(label: &str, name: &str) -> Part {
    part(label).of([scene(name).cut(0, 0, 432, 644)])
}

pub fn stack_review() -> Board {
    board("A long stack in Changes").status(Status::Ready).of([
        says("Changes starts on the workspace, including local edits. A pull request number opens its committed changes. Click Checkout to return to the workspace."),
        section("From one branch to a long stack").id("cases").of([
            says("Keep the base and totals above the files. Only a stack needs a second column. The two lists scroll independently. Pin Checkout to the nearer edge when its row scrolls away."),
            across()
                .gap(Space::XXLarge)
                .of([example("One branch, three files", "few-changes"), example("Based on another branch", "stack-files")]),
            across().gap(Space::XXLarge).of([
                example("Three pull requests, workspace edits included", "changes-stack"),
                example("Three selected from a longer stack", "changes-range"),
            ]),
        ]),
        section("Change the base without changing the tip").id("picking").of([
            says("Click the base, then point to a lower pull request. Preview the range until the second click. Escape cancels. Shift-click and drag are shortcuts. The base stays unmarked."),
            across().gap(Space::XXLarge).of([
                example("Open the base picker", "changes-choosing"),
                example("Preview the selection", "changes-base-preview"),
                example("Checkout inside the selection", "changes-range-inside"),
            ]),
        ]),
        section("Which files am I reading?").id("views").of([
            says("The list and tree show the selected comparison. All files shows the checkout. Return to Changes to resume the comparison."),
            across().gap(Space::XXLarge).of([
                example("Changes as a list", "changes-range"),
                example("The same changes in folders", "changes-range-tree"),
                example("All files", "changes-range-all-files"),
            ]),
        ]),
        section("Which branches belong in the picker?").id("branches").of([
            says("A managed clone offers workspace and remote branches. In a personal clone, Update fast-forwards the local default branch to the last fetched upstream commit and keeps the selected base."),
            across()
                .gap(Space::XXLarge)
                .of([example("Managed clone", "changes-managed"), example("Your clone with a remote", "changes-update")]),
            across()
                .gap(Space::XXLarge)
                .of([example("Update blocked", "changes-update-blocked"), example("No remote", "changes-local-only")]),
        ]),
    ])
}
