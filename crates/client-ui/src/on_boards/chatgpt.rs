use look::on_boards::Undecided;

use crate::chatgpt::{self, Panel};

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
        let panel = match view {
            PlanView::Connect => Panel::Connect,
            PlanView::Waiting => Panel::Waiting,
            PlanView::Declined => Panel::Declined,
            PlanView::Confirm => Panel::Confirm("ada@example.com"),
            PlanView::Renew => Panel::Renew("ada@example.com"),
            PlanView::Usage => return chatgpt::usage(window, cx),
        };
        chatgpt::panel(panel, None, true, |_, _| {}, |_, _| {}, cx)
    })
}
