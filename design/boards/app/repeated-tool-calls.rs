// The count in the transcript and what opens under it.
use board::prelude::*;
use client_transcript::on_boards::RepeatedCalls;

fn pane(width: Width) -> Part {
    match width {
        Width::Compact => stack().width(390),
        Width::Regular | Width::Wide => stack().width(928),
    }
}

fn example(id: &'static str, width: Width, calls: RepeatedCalls) -> Part {
    pane(width)
        .id(id)
        .pad_y(Space::Large)
        .fill(Color::pane())
        .ink(Color::text())
        .of([reuse(id, frame("calls", client_transcript::on_boards::repeated_calls(calls)))])
}

fn closed(_: Combination, width: Width) -> Part {
    stack().gap(Space::XXLarge).of([
        part("Two calls").of([example("pair", width, RepeatedCalls::Two)]),
        part("The third call").of([example("three", width, RepeatedCalls::Three)]),
        part("Eighteen calls").of([example("many", width, RepeatedCalls::Many)]),
        part("Three tools in succession").of([example("mixed", width, RepeatedCalls::Mixed)]),
        part("The fourth call fails").of([example("failure", width, RepeatedCalls::Failed)]),
    ])
}

fn opened(_: Combination, width: Width) -> Part {
    stack().gap(Space::XXLarge).of([
        part("All three calls").of([example("open", width, RepeatedCalls::Open)]),
        part("Find takes you to “station clock”").of([example("found", width, RepeatedCalls::Found)]),
    ])
}

fn sizes(draw: fn(Combination, Width) -> Part) -> Part {
    across().align(Align::Start).gap(Space::XXLarge).of([
        each([Combination::COMPUTER]).down([Width::Wide]).draws(draw),
        each([Combination::PHONE]).down([Width::Compact]).draws(draw),
    ])
}

pub fn repeated_tool_calls() -> Board {
    board("Repeated tool calls").status(Status::Ready).of([
        says("Keep the conversation in sight when the agent calls the same tool over and over."),
        section("Three in a row").id("closed").of([
            says("Group three or more consecutive calls to the same tool, even with different inputs. A different server or any other line ends the group."),
            says("Keep a call that shows an individual description on a separate line. It breaks the group, as do failed and denied calls."),
            says("The count comes last as “×3” in smaller, muted text, leaving room for the tool and server names."),
            sizes(closed),
        ]),
        section("Opening a group").id("opened").of([
            says("Click the line with the count to show every call in order. The arrow points down while the group is open. Click the same line to close it."),
            says("Indent the calls and their results as far as the items in an open group of background work. A faint line runs down from the arrow and turns right at a square corner beside the last call."),
            says("Each call opens separately. Going to a match in Find opens both the group and the call. An open group stays open as more calls arrive."),
            sizes(opened),
        ]),
    ])
}
