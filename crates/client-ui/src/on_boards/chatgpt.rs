use gpui_kit::component::h_flex;
use gpui_kit::{IntoElement as _, ParentElement as _, Styled as _, div};
use look::on_boards::Undecided;
use look::{ButtonKind, ControlSize, Space, Typeset as _};

#[derive(Clone, Copy)]
pub enum PlanView {
    Connect,
    Waiting,
    Declined,
    Confirm,
    Renew,
    Usage,
}

pub fn chatgpt(view: PlanView) -> Undecided {
    Undecided::new(move |window, cx| {
        let colors = look::colors(cx);
        let usage = look::button("manage-plan", ButtonKind::Borderless, ControlSize::Small, "Manage usage");
        if matches!(view, PlanView::Usage) {
            return h_flex()
                .gap(Space::Small)
                .typeset(look::Type::Detail, window)
                .text_color(colors.text_muted)
                .child("Using ChatGPT plan")
                .child(usage)
                .into_any_element();
        }
        let (title, lead) = words(view);
        let mut buttons = h_flex().justify_end().gap(Space::Small);
        if matches!(view, PlanView::Confirm) {
            buttons =
                buttons.child(usage).child(look::button("got-it", ButtonKind::Main, ControlSize::Regular, "Got it"));
        } else {
            buttons = buttons.child(look::button("cancel", ButtonKind::Outlined, ControlSize::Regular, "Cancel"));
            if !matches!(view, PlanView::Waiting) {
                buttons = buttons.child(look::button(
                    "continue-chatgpt",
                    ButtonKind::Main,
                    ControlSize::Regular,
                    "Continue with ChatGPT",
                ));
            }
        }
        let mut panel = look::card(look::CardKind::Inset, look::CardWidth::Fills)
            .roomy()
            .heading(look::card_heading(title))
            .under_heading(div().text_color(colors.text_muted).child(lead));
        if matches!(view, PlanView::Declined) {
            panel = panel.child(
                div().text_color(colors.error).child("To continue, allow Roundhouse to use your plan in ChatGPT."),
            );
        }
        panel.child(buttons).into_any_element()
    })
}

fn words(view: PlanView) -> (&'static str, &'static str) {
    match view {
        PlanView::Connect | PlanView::Declined => (
            "Use your ChatGPT plan with Codex",
            "Chats, queued prompts and automatic titles use your plan or credits.\n\
             Image generation isn’t included. Only connect a hub and workers you control.",
        ),
        PlanView::Waiting => (
            "Finish signing in with ChatGPT",
            "Choose your account and workspace, then allow Roundhouse to use your plan.",
        ),
        PlanView::Confirm => (
            "You’re using your ChatGPT plan",
            "Codex uses the plan or credits for ada@example.com. Manage limits in ChatGPT settings.",
        ),
        PlanView::Renew => {
            ("Renew ada@example.com", "Sign in to the same ChatGPT account and workspace to keep your chats connected.")
        }
        PlanView::Usage => unreachable!(),
    }
}
