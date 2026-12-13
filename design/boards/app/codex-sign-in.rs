// The account menu opens one panel in the list of logins kept on this hub.
use board::prelude::*;
use client_ui::on_boards::PlanView;

fn panel(id: &'static str, view: PlanView) -> Part {
    stack().width(720).of([frame(id, client_ui::on_boards::chatgpt(view))])
}

pub fn codex_sign_in() -> Board {
    board("Use a ChatGPT plan with Codex").status(Status::Ready).of([
        says("In Settings, open Agents and look for Added, the accounts this hub keeps."),
        section("1. Connect account").id("choose").of([
            says("Click Connect account beside Added. Choose Codex from the menu. Claude Code still opens its token form."),
            screen("plan-menu").built("codex").window().ring(861, 554, 189, 122).id("menu"),
        ]),
        section("2. Choose Codex").id("open").of([
            says("The list scrolls to show an inset panel above the accounts. The title and buttons share one line. When space is tight, the buttons move together below the title. Continue with ChatGPT opens the browser."),
            screen("plan-connect").built("codex").window().id("inline"),
        ]),
        section("3. Sign in").id("sign-in").of([
            says("The same panel stays open while you sign in. Cancel closes it. If you grant plan access, confirm with Got it. Otherwise you can try again here."),
            across().gap(Space::XLarge).align(Align::Start).of([
                part("Before signing in").of([panel("start", PlanView::Connect)]),
                part("Browser open").of([panel("browser", PlanView::Waiting)]),
            ]),
            across().gap(Space::XLarge).align(Align::Start).of([
                part("Plan access declined").of([panel("declined", PlanView::Declined)]),
                part("Plan access granted").of([panel("success", PlanView::Confirm)]),
            ]),
        ]),
        section("4. After Got it").id("connected").of([
            says("The panel closes. The account stays under Added. The first Codex account becomes the default for new Codex chats. Existing chats keep their login."),
            screen("plan-connected").built("codex").window().ring(837, 280, 210, 40).ring(317, 600, 730, 50).id("added"),
        ]),
        section("Renew an account").id("renewal").of([
            says("Open the menu at the end of the account’s row and choose Renew. The panel opens under that row. Disconnect asks first."),
            screen("plan-options").built("codex").window().id("account-menu"),
            screen("plan-renew").built("codex").window().id("renewing"),
            panel("renew", PlanView::Renew),
        ]),
        section("Check usage in a chat").id("in-chat").of([
            says("Hover over the context meter in the composer. Manage usage opens ChatGPT settings."),
            screen("plan-usage").built("codex").window().ring(459, 724, 296, 78).id("chat"),
            part("Under the account name").width(300).of([frame("usage", client_ui::on_boards::chatgpt(PlanView::Usage))]),
        ]),
    ])
}
