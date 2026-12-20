// Following pull requests: a chat following one until its checks pass, as the app would show it, at a desk and on a
// phone. What's decided and not yet in the app is built as the app would draw it, in the `on_boards` of `look` and
// `client_transcript`, until the feature is. The rings on the following chat's window are placed by hand.

use board::prelude::*;

// What a case of a drawing shows.
fn case(words: &str) -> Part {
    text(words).canvas(Canvas::Label).ink(Color::text_muted())
}

// A case: what it shows, over what's drawn of it.
fn labelled(words: &str, drawn: Part) -> Part {
    stack().gap(Space::Small).of([case(words), drawn])
}

// Cases one under another, with room between them so each reads as one.
fn cases() -> Part {
    stack().gap(Space::XXLarge)
}

// A drawing at a desk, with the same drawn for a phone in a compact layout beside it.
fn and_on_a_phone(desk: Part, phone: Part) -> Part {
    across().align(Align::Start).gap(Space::XXLarge).of([desk, phone])
}

fn phone(drawn: fn(Combination, Width) -> Part) -> Part {
    each([Combination::PHONE]).down([Width::Compact]).draws(drawn)
}

// A stretch of a chat, `width` wide, as the transcript sets it.
fn chat(width: u16) -> Part {
    stack().width(width).pad_x(Space::Small).gap(Space::Small).fill(Color::pane()).ink(Color::text())
}

// An agent's reply, as the transcript sets a paragraph of one.
fn reply(words: &str) -> Part {
    text(words).typeset(Type::Body).ink(Color::text())
}

// A chat following #12 until its required checks pass, `width` wide, with the pull request named by its chip on its
// line and in its news, which is titled by what happened, as O10 decided, and the failed check named on its line while
// it stands, as O11 decided.
fn followed(width: u16) -> Part {
    cases().of([
        labelled(
            "While it follows",
            chat(width).id("following").of([
                reply("I've opened #12, and I'm following it until its required checks pass."),
                frame(
                    "line",
                    client_transcript::follow_line("line", "2 required checks running").chip(look::chip(ChipKind::PullRequest, ChipSize::Regular, "#12").state(PullRequestState::Open)),
                ),
            ]),
        ),
        labelled(
            "A check fails, and it keeps following",
            chat(width).id("problem").of([
                frame(
                    "failed",
                    client_transcript::call_line("failed", Lucide::GitPullRequest, "Checks failed")
                        .chip(look::chip(ChipKind::PullRequest, ChipSize::Regular, "#12").state(PullRequestState::Open))
                        .summary("lint")
                        .opens(false),
                ),
                reply("The lint check failed on an unused import. I've removed it and pushed again."),
                frame(
                    "line-again",
                    client_transcript::follow_line("line-again", "2 required checks running").chip(look::chip(ChipKind::PullRequest, ChipSize::Regular, "#12").state(PullRequestState::Open)),
                ),
            ]),
        ),
        labelled(
            "A check fails, and it leaves the fix to you",
            chat(width).id("standing").of([
                frame(
                    "left-to-you",
                    client_transcript::call_line("left-to-you", Lucide::GitPullRequest, "Checks failed")
                        .chip(look::chip(ChipKind::PullRequest, ChipSize::Regular, "#12").state(PullRequestState::Open))
                        .summary("lint")
                        .opens(false),
                ),
                reply("The lint check failed on a rule that was turned on today, so I've left it for you to decide."),
                frame(
                    "line-failed",
                    client_transcript::follow_line("line-failed", "lint failed").chip(look::chip(ChipKind::PullRequest, ChipSize::Regular, "#12").state(PullRequestState::Open)),
                ),
            ]),
        ),
        labelled(
            "Its required checks pass, which is what it followed until",
            chat(width).id("until").of([
                frame(
                    "passed",
                    client_transcript::call_line("passed", Lucide::GitPullRequest, "Checks passed")
                        .chip(look::chip(ChipKind::PullRequest, ChipSize::Regular, "#12").state(PullRequestState::Open))
                        .opens(false),
                ),
                reply("#12's required checks passed, so I've added it to the merge queue."),
            ]),
        ),
        labelled(
            "You stop it",
            chat(width).id("you-stop").of([
                frame(
                    "stopped",
                    client_transcript::call_line("stopped", Lucide::BellOff, "Stopped following")
                        .chip(look::chip(ChipKind::PullRequest, ChipSize::Regular, "#12").state(PullRequestState::Open))
                        .set_apart("by you")
                        .opens(false),
                ),
                reply("I've stopped following #12, and left it as it is."),
            ]),
        ),
    ])
}

fn followed_on_a_phone(_: Combination, _: Width) -> Part {
    followed(362)
}

pub fn following_pull_requests() -> Board {
    board("Following pull requests").status(Status::Ready).of([
        says("A chat following a pull request until its checks pass, as the app would show it, at a desk and on a phone. O10 and O11 are the decisions #556 records."),
        section("Following").id("following").of([stack().of([
            explained(
                "A pull request's chip, on its line and in its news",
                "While it follows, a line at the chat's end says where it stands, naming a check that failed while it stands. Its news is titled by what happened. As O10 and O11 decided.",
            )
            .of([and_on_a_phone(reuse("pull-request", followed(776)), reuse("pull-request", phone(followed_on_a_phone)))]),
            explained(
                "Its light while it follows",
                "A chat with a follow and no turn has the slower light, on the workspace's row in the sidebar and on the chat's tab, both ringed.",
            )
            .of([scene("following-pull-request").window().ring(8, 293, 272, 35).ring(296, 42, 198, 36)]),
        ])]),
    ])
}
