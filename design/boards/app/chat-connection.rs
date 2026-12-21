// The hub is reachable but one open chat has stopped receiving updates.
use board::prelude::*;

fn warning(id: &'static str, waiting: bool) -> Part {
    frame(id, client_transcript::chat_disconnected(waiting, None))
}

fn phone(_: Combination, _: Width) -> Part {
    stack().id("header-phone").width(402).height(902).fill(Color::pane()).ink(Color::text()).of([
        scene("phone/chat-steering").cut(0, 0, 402, 106),
        stack()
            .at(0, 106)
            .width(402)
            .fill(Color::pane())
            .of([warning("phone-top", false), scene("phone/chat-steering").cut(0, 106, 402, 561)]),
        stack().at(0, 707).width(402).of([scene("phone/chat-steering").cut(0, 707, 402, 167)]),
    ])
}

pub fn chat_connection() -> Board {
    board("When one chat disconnects").status(Status::Ready).of([
        says("If one chat stops receiving updates, try to reconnect after one, two and four seconds before showing a warning."),
        section("Under the chat tabs").id("header").of([
            says("Keep the warning beside the chat’s name as you scroll. It applies to the whole chat, so keep Retry separate from Send and from actions on replies."),
            stack().id("header-desktop").width(598).fill(Color::pane()).ink(Color::text()).height(920).of([
                scene("conversation").cut(290, 0, 598, 80),
                stack()
                    .at(0, 80)
                    .width(598)
                    .fill(Color::pane())
                    .of([warning("top", false), scene("conversation").cut(290, 80, 598, 780)]),
            ]),
        ]),
        section("Under the title on a phone").id("phone").of([
            says("Keep the last reply and the draft in place. Retry reconnects the chat without sending anything or restarting the agent."),
            each([Combination::PHONE]).down([Width::Compact]).draws(phone),
        ]),
        section("After you choose Retry").id("retry").of([
            says("Keep the warning in place while the chat reconnects. Remove it when the chat catches up. If the attempts fail, offer Retry again."),
            stack().width(598).fill(Color::pane()).ink(Color::text()).of([warning("waiting", true)]),
        ]),
    ])
}
