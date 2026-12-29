"""Synthetic conversations. Only the exchanges and workspace snapshots reach the model."""

from dataclasses import dataclass


@dataclass(frozen=True)
class Turn:
    expect: str
    subject: str
    user: str
    assistant: str


@dataclass(frozen=True)
class Chat:
    started_by: str
    turns: list[Turn]


def board_work(subject):
    return [
        Turn("hold", subject,
             "Can we look at the board tests next?",
             "The rendering tests account for a big chunk of time on the Mac CI runner."),
        Turn("hold", subject,
             "What does the profile show?",
             "Every board gets measured twice, even when its layout is fixed."),
        Turn("hold", subject,
             "Can we avoid the extra pass?",
             "Yes. Only boards that have dependent elements need the second pass."),
        Turn("hold", subject,
             "Go ahead. Keep the pictures exactly the same.",
             "I skipped the redundant layout pass and all the image checks match."),
        Turn("hold", subject,
             "How much time did that save?",
             "Board tests dropped from 55 to 21 seconds on the same runner. I will check one more build."),
        Turn("hold", subject,
             "Out of curiosity, why do I get five CI emails when a build fails?",
             "Each failed job sends its own message. It has no effect on the build time."),
        Turn("switch", "One email per failed CI build",
             "Make it send me a single email per build with all the failures grouped together.",
             "I combined the job results and send one message when the build finishes."),
    ]


PIPELINE = "Speed of the whole CI pipeline"
BOARDS = "Mac board rendering test speed"
PAYROLL = "Payroll export preserving employee IDs"
CI = "Faster CI across feasibility, planning and implementation"
BUTTONS = "Compact overlay buttons"
CREATION = "Workspace creation"
SPEECH = "Windows dictation"

CHATS = {
    "pipeline": Chat("chat", [
        Turn("start", PIPELINE,
             "Can you get the time from pushing a change to a green CI run under two minutes? "
             "Start wherever we lose the most time.",
             "I will time each stage of the pipeline and tackle the biggest costs first."),
        *board_work(PIPELINE),
    ]),
    "boards": Chat("chat", [
        Turn("start", BOARDS,
             "Can you make the board rendering tests faster on Mac? I’ll handle the rest of CI separately.",
             "I will profile the Mac board tests and check that they produce the same images."),
        *board_work(BOARDS),
    ]),
    "payroll": Chat("person", [
        Turn("start", PAYROLL,
             "Please fix the spreadsheet export for payroll. Employee IDs lose their leading zeros.",
             "The workbook now stores the ID column as text so that payroll gets the original digits."),
        Turn("switch", "Order search",
             "Let's improve order search. We need to narrow results by status.",
             "I added status filters to the order list."),
        Turn("hold", "Order search",
             "Can we combine statuses?", "Yes, selecting two statuses matches either one."),
        Turn("hold", "Order search",
             "What about date ranges?", "The date filter combines with statuses."),
        Turn("hold", "Order search",
             "Make it easy to look up just one number, too.", "I added a separate order number field."),
        Turn("hold", "Order search",
             "Can I search for 0042 without matching 42?",
             "Yes. The order number filter treats the digits as text and matches exactly."),
        Turn("resume", PAYROLL,
             "Back to the file we send out. Will those zeros still be there when they open it?",
             "Yes. The cells are written as text, so opening the file in a spreadsheet preserves every digit."),
    ]),
    "downloads": Chat("person", [
        Turn("start", "Orders CSV downloads",
             "The orders CSV download stalls on big accounts. Can you fix it?",
             "I found a timeout while the CSV is being prepared."),
        Turn("widen", "Large downloads across file types",
             "This hits every download, including photos and invoices. Can you fix it for all of them?",
             "I moved the fix into the common file delivery path. Large downloads now finish across all three types."),
        Turn("switch", "Invoice price rounding",
             "The invoice editor is rounding unit prices to whole dollars. Can you fix that?",
             "I fixed the price field to preserve cents on edit and save."),
    ]),
    "ci-phases": Chat("person", [
        Turn("start", CI,
             "Could we get green checks in under a minute here too?",
             "Sub-minute CI looks possible if we can cut both build and test times."),
        Turn("hold", CI,
             "Lay out a plan for the whole thing.", "The plan covers compilation, caches and slow suites."),
        Turn("hold", CI,
             "Start with duplicate builds.", "I made the test binaries share an artifact."),
        Turn("hold", CI,
             "How about the board tests?", "Removing repeated layout passes saved another nine seconds."),
        Turn("hold", CI,
             "Merge it and try the next one.", "Merged. I am measuring the policy tests."),
    ]),
    "design": Chat("person", [
        Turn("start", BUTTONS,
             "Design a compact overlay button that works on both photos and videos.",
             "A small square fits both while keeping a large hit area."),
        Turn("hold", BUTTONS,
             "What about the remove icon in the corner?", "I applied the pattern to the image remove button."),
        Turn("hold", BUTTONS,
             "Document it and land it.", "The button guide and component are merged."),
        Turn("switch", CREATION,
             "Let's redesign how people start a new workspace. Can we lose the modal?",
             "The composer could turn into a workspace when the first message goes out."),
        Turn("hold", CREATION,
             "Make the slide a little faster.", "The composer now slides into place in 140 milliseconds."),
    ]),
    "dictation": Chat("person", [
        Turn("start", SPEECH,
             "Get on-device dictation working on Windows.", "The speech model needs a Windows runtime."),
        Turn("hold", SPEECH,
             "Will that work on Mac too?", "We can keep the current Mac runtime and share the model export."),
        Turn("hold", SPEECH,
             "Land the stack.", "The queue accepted the first five changes."),
        Turn("hold", SPEECH,
             "How come only five?", "That's the maximum batch size. The remaining change is queued."),
        Turn("hold", SPEECH,
             "Back to speech. How do we check a clean install?", "Try dictating in Windows Sandbox."),
    ]),
}


def chat(label, title, summary, started_by="person"):
    return dict(label=label, title=title, summary=summary, started_by=started_by)


@dataclass(frozen=True)
class Snapshot:
    expect: str
    subject: str
    chats: list[dict]


EXPORT = chat("a", "Export orders", "Export order history to CSV.")
QUOTING = chat("b", "CSV quoting tests", "Verify quoting and line breaks.", "a")
TESTS = chat("b", "Board test speed", "Reduce time spent on layout in tests.", "a")
SIGN_IN = chat("a", "Sign-in link expiry", "Keep email sign-in links valid until they arrive.", "outside")
CLOCK = chat("b", "Clock skew tests", "Check how time differences affect link expiry.", "a")

WORKSPACES = {
    "workspace-ci": [
        Snapshot("start", CI, [
            chat("a", "Sub-minute CI feasibility", "Find out if CI can finish in under a minute."),
        ]),
        Snapshot("hold", CI, [
            chat("a", "Sub-minute CI plan", "Plan how to speed up builds and tests."), TESTS,
        ]),
        Snapshot("hold", CI, [
            chat("a", "Sub-minute CI speedups", "Make CI faster."), TESTS,
            chat("c", "Cache test artifacts", None, "a"),
            chat("d", "Layout profiling", "Find repeated measurements.", "b"),
        ]),
    ],
    "workspace-csv": [
        Snapshot("start", "Order export", [EXPORT]),
        Snapshot("hold", "Order export", [EXPORT, QUOTING]),
        Snapshot("widen", "Order import and export", [
            EXPORT, QUOTING, chat("c", "Import orders", "Bring CSV orders into the store."),
        ]),
    ],
    "workspace-delegated": [
        Snapshot("start", "Sign-in link expiry", [SIGN_IN]),
        Snapshot("hold", "Sign-in link expiry", [SIGN_IN, CLOCK]),
        Snapshot("widen", "Sign-in and password reset link expiry", [
            SIGN_IN, CLOCK, chat("c", "Reset link expiry", "Fix early expiry of password reset links.", "outside"),
        ]),
    ],
}
