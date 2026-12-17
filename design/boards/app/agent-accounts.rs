// An account can be open in Settings while new chats go to a different account.
use board::prelude::*;

fn example(name: &str, title: &str) -> Part {
    part(title).of([screen(name).built("agents-one-row").window().id(name)])
}

fn machines() -> Part {
    section("Logins reported by a machine").id("machine-details").of([
        says("Under Machine logins, show the machine and when this agent last reported the login. Opening it shows any plan and limits the agent reported. Sign in or out on the machine itself."),
        says("Antigravity lists each machine separately, even when two report the same email. Show the email when available, the login method when known, or Signed in when that’s all the machine reported. A configured key can still fail."),
        grid(4).gap(Space::XXLarge).of([
            example("nav-local", "Open the login on Local while Work stays the default"),
            example("nav-antigravity", "See one email on two machines, an API key and a login without an email"),
            example("nav-local-small", "Read the login details in a narrow window"),
            example("nav-antigravity-small", "Compare machine logins in a narrow window"),
        ]),
    ])
}

fn preferences() -> Part {
    section("Settings for one agent").id("preferences").of([
        says("Keep one settings row above the logins. Its second line shows how the hub assigns new chats. Open the row to change the default or adjust settings that apply to every account for that agent."),
        says("With room for two columns, the login list scrolls under the fixed row. Selecting the row opens settings in place of account details. With one column, open settings on a page with a way back to the agent."),
        grid(4).gap(Space::XXLarge).of([
            example("nav-auto-home", "See Automatic while inspecting a login"),
            example("nav-auto", "Open Claude Code settings"),
            example("nav-end", "Keep the settings row in reach at the end of ten hub logins"),
            example("nav-settings-small", "Open settings in a narrow window"),
        ]),
    ])
}

fn accounts() -> Part {
    section("Open an account").id("accounts").of([
        says("Choose an agent with the tabs. Under Hub logins, show the accounts you connected to this hub, including ones you can reconnect. Under Machine logins, show the logins this agent found on its machines. The highlight follows the account you open. Only the picker changes the default for new chats."),
        says("Show the list from the first login onward. When there’s room, open the first login beside it. In a narrow window, start on the list and open the details from the row. Adding a second login keeps the layout in place."),
        says("Reserve status icons in the login list for warnings. Use amber for a login that expires soon and red for one that expired. Show Disconnected in muted text. Keep the green check beside Connected in the account details."),
        says("Keep each limit, its short bar, the amount left and the reset time together on one line. A weekly reserve still marks the bar."),
        grid(3).gap(Space::XXLarge).of([
            example("nav-home", "Open Work when it’s the default"),
            example("nav-personal", "Check Personal while Work stays the default"),
            example("nav-blocked", "See when the default login expires"),
            example("nav-single", "Keep Work in the list when it’s the only login"),
            example("nav-single-settings", "Open settings beside the same login"),
            example("nav-single-small", "Start with the list even with one login"),
        ]),
    ])
}

fn narrow() -> Part {
    section("With less room").id("narrow").of([
        says("When the list and details no longer fit together, use Hub logins as the first column heading and keep Machine logins below it. The whole row opens the account. The back button names the agent and returns to its list."),
        grid(4).gap(Space::XXLarge).of([
            example("nav-home-narrow", "Compare both limits alongside the login status"),
            example("nav-home-small", "Move status under the name and keep both limits"),
            example("nav-personal-small", "Open Personal"),
            example("nav-renew-small", "Keep Personal and its expiry date above the form"),
        ]),
    ])
}

fn defaults() -> Part {
    section("Where new chats go").id("defaults").of([
        says("Offer accounts with a usable login. For Claude Code, offer Automatic first and explain how it chooses an account for each new chat. Existing chats keep their accounts. Flag an unavailable default in the settings row and explain how to recover in the details."),
        grid(4).gap(Space::XXLarge).of([
            example("nav-settings", "See the default and the Claude Code safety switch together"),
            example("nav-picker", "Compare the week left on each account"),
            example("nav-changed", "See the summary change after choosing Personal"),
            example("nav-blocked-settings", "Renew Work or choose another default"),
        ]),
    ])
}

fn connect() -> Part {
    section("Connect an account").id("connect").of([
        says("Connect account starts the sign-in for the active tab. The first connection becomes that agent’s default. Forms share the page background. Give the command and fields their own fills."),
        grid(4).gap(Space::XXLarge).of([
            example("nav-empty", "Before the first connection"),
            example("nav-first", "Connect Claude Code with a token"),
            example("nav-unknown", "Wait for the first usage report"),
            example("nav-connect", "Add another account beside the list"),
        ]),
    ])
}

fn per_agent() -> Part {
    section("Which settings apply").id("per-agent").of([
        says("Move Skip Claude’s safety checks from General to Claude Code settings. Keep the hub’s saved choice for Claude Code. The switch starts off on a new hub and is available before the first account connects."),
        says("With the switch on, the hub can approve tool requests only from Claude Code chats with full access. Questions and plans still wait for a person, as does every request in plan mode."),
        says("For Codex, choose a specific account for new chats. Antigravity uses machine logins and has no default to pick."),
        grid(4).gap(Space::XXLarge).of([
            example("nav-empty-settings", "Before connecting a Claude Code account"),
            example("nav-settings-on", "Allow Claude Code to run flagged commands with full access"),
            example("nav-team", "See which ChatGPT account new Codex chats use"),
            example("nav-team-picker", "Choose between two ChatGPT accounts"),
        ]),
    ])
}

fn codex() -> Part {
    section("Sign in with ChatGPT").id("codex").of([
        says("Connect account on the Codex tab starts ChatGPT sign-in directly. Show each step in the account area. Continue with ChatGPT opens the browser. Choose an account and workspace and allow Roundhouse to use the plan."),
        says("Return to Roundhouse and choose Got it to open the connected account. If you decline access, you can try again. Cancel closes the sign-in form. To renew, choose Renew in account details and sign in to the same account and workspace so existing chats stay connected."),
        grid(3).gap(Space::XXLarge).of([
            example("nav-codex-first", "Connect the first ChatGPT account"),
            example("nav-waiting", "Wait for the browser"),
            example("nav-declined", "Try again after declining access"),
            example("nav-confirmed", "Confirm the connection"),
            example("nav-plan", "Check the plan"),
            example("nav-reauthorize", "Renew with the same account and workspace"),
        ]),
    ])
}

fn chat_usage() -> Part {
    section("Check ChatGPT usage in a chat").id("in-chat").of([
        says("Hover over the context meter in the composer. Manage usage opens ChatGPT settings."),
        screen("plan-usage").window().ring(459, 724, 296, 78).id("chat"),
        part("Under the account name").width(300).of([frame("usage", client_ui::on_boards::chatgpt_usage())]),
    ])
}

fn reserves() -> Part {
    section("Weekly reserve").id("reserve").of([
        says("Show what’s left and when the limit resets. Preview a reserve before saving it. Once the account reaches its reserve, Automatic stops assigning new chats to it."),
        grid(4).gap(Space::XXLarge).of([
            example("nav-reserve-preview", "Set aside a quarter of the week on Work"),
            example("nav-saved", "See the saved amount beside the usage bar"),
            example("nav-low", "Personal has started using its reserve"),
            example("nav-low-small", "Show the amount even in a narrow window"),
        ]),
    ])
}

fn logins() -> Part {
    section("Manage a login").id("logins").of([
        says("Renew takes the place of the account details. Cancel returns to the same account. Disconnect asks for confirmation. Machine logins stay on their machines, so the hub can only show their details."),
        grid(3).gap(Space::XXLarge).of([
            example("nav-renew", "Renew Personal without losing the list"),
            example("nav-disconnect", "Confirm before disconnecting Personal"),
            example("nav-disconnected", "Reconnect an account the hub remembers"),
        ]),
    ])
}

pub fn agent_accounts() -> Board {
    board("Agents in Settings").status(Status::Ready).of([
        says("Each tab belongs to an agent. Local installation opens Machine providers → Local, where you choose the managed or system CLI for that agent. The same installation serves all projects on this hub."),
        preferences(),
        accounts(),
        machines(),
        narrow(),
        defaults(),
        per_agent(),
        connect(),
        codex(),
        chat_usage(),
        reserves(),
        logins(),
    ])
}
