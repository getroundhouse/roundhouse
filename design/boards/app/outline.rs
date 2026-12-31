// The transcript folds around a prompt while the composer and the ticks stay in place.
use board::prelude::*;

pub fn outline() -> Board {
    board("Chat outline").status(Status::Ready).of([
        says("Keep up to thirteen marks beside the chat. Fold replies away to see numbered prompts in the same column. Browsing leaves the reading position alone until a jump."),
        section("With a pointer").id("pointer").of([
            says("Keep the ticks at the top right. Use the full height of the chat for the prompts. When they all fit beside their ticks, move only the highlight."),
            says("Rest on a tick to preview. Skim along the ticks or scroll through the prompts. Keep the prompts still as the pointer crosses to them. Click a tick or prompt to jump. Move into empty space or press Escape to return."),
            across().gap(Space::Large).of([scene("outline"), scene("outline-list")]),
        ]),
        section("By touch").id("touch").of([
            says("Keep the ticks centred on the right. Drag to preview and lift to jump. Hold near either end to keep going. Tap to browse at leisure, then tap a prompt or tap outside to cancel."),
            says("Past the lower edge, the prompts keep moving up with resistance. The ring fills around Jump to latest. A stronger tap means lifting goes to the end of the reply. Slide back to choose a prompt instead."),
            across().gap(Space::Large).of([scene("phone/outline-list"), scene("phone/outline-latest")]),
        ]),
        section("Prompts from another chat").id("from-chat").of([
            says("Your prompts have solid ticks. A hollow tick marks a prompt from another chat, with its sender above the preview. A dot marks a compaction or a retry that rebuilds context. Follow updates, agent switches, proposal responses and question replies stay out."),
            across().gap(Space::Large).of([scene("outline-sender"), scene("outline-compactions-list")]),
        ]),
    ])
}
