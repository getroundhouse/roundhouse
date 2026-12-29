// A chat's usage bars and card say what's left of the limits its account has.
use board::prelude::*;
use client_ui::on_boards::UsageChat;

fn reserve() -> Part {
    section("Using the reserve").id("in-reserve").of([
        says("Keep the bars the same size. Only the week turns amber. The card explains why Automatic skips this account when placing new chats. Using the reserve doesn’t move this chat."),
        says("Rest the pointer on the bars or Tab to them. Tab to Move when another login works. Keep the card open while choosing. Escape closes the menu first, then the card."),
        across().gap(Space::XXLarge).align(Align::Start).of([
            part("Weekly bar beside the ring").width(300).of([scene("usage-in-reserve").cut(614, 297, 300, 44)]),
            part("Another account available")
                .width(300)
                .of([frame("can-move", client_ui::on_boards::usage_card(UsageChat::CanMove))]),
            part("Long login").width(300).of([frame("long-login", client_ui::on_boards::usage_card(UsageChat::LongLogin))]),
        ]),
        says("With no other working login, leave out Move. Once the week resets, clear the explanation."),
    ])
}

fn standing() -> Part {
    section("Primary and secondary").id("standing").of([says(
        "Each agent says which of an account's limits is primary and which is secondary. The primary is the week. The composer draws two bars, the primary over the secondary, from the limits the chat's model spends from. An account's row in Settings draws the primary.",
    )])
}

fn card() -> Part {
    section("The card").id("card").of([
        says("Hover over the bars or Tab to them to see how much the chat can still use and when it comes back. The chat's primary and secondary are in full, each three lines whatever it says. Under a rule, the account's other limits are a line each beneath their group's heading, without a reset time."),
        says("A group's name is its provider's, and is said once over its limits. A limit with all of it left and no reset time says Not used yet. One partly used that gives no reset time keeps the line empty, so the next limit starts at the same height. An amount that isn't a share, such as credits, is a line with no bar under its own rule, in its agent's words."),
        across().gap(Space::XXLarge).align(Align::Start).of([
            part("Two limits and credits, one limit with nothing used").of([frame("two", client_ui::on_boards::usage_card(UsageChat::TwoLimits))]),
            part("A reserved week, and a week for each model").of([frame("models", client_ui::on_boards::usage_card(UsageChat::AModelWithAWeek))]),
            part("Two groups of models, the chat on the first").of([frame("groups", client_ui::on_boards::usage_card(UsageChat::GroupsOfModels))]),
        ]),
        says("In its reserve, a week's share and bar turn to the warning colour and its line says so. With one limit heard, the card has one. An agent that doesn't say which limit is primary has its first two in full, in the order it lists them, and the others by their old names."),
        across().gap(Space::XXLarge).align(Align::Start).of([
            part("In reserve without another login").of([frame("reserve", client_ui::on_boards::usage_card(UsageChat::InReserve))]),
            part("Only the week heard").of([frame("one", client_ui::on_boards::usage_card(UsageChat::OneHeard))]),
            part("No primary said, and a long name").of([frame("unsaid", client_ui::on_boards::usage_card(UsageChat::NoStanding))]),
        ]),
    ])
}

pub fn chat_usage() -> Board {
    board("Usage in a chat").status(Status::Ready).of([
        says("A chat shows how much is left of the limits its account has: two bars in the composer, and a card over them with the rest."),
        standing(),
        card(),
        reserve(),
    ])
}
