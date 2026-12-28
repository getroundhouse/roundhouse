// An account can be open in Settings while new chats go to a different account.
use board::prelude::*;

fn machines() -> Part {
    section("Logins reported by a machine").id("machine-details").of([
        says("Under Machine logins, show the machine and when this agent last reported the login. Opening it shows any plan and limits the agent reported. Sign in or out on the machine itself."),
        says("Antigravity lists each machine separately, even when two report the same email. Show the email when available, the login method when known, or Signed in when that’s all the machine reported. A configured key can still fail."),
        grid(4).gap(Space::XXLarge).of([
            part("Open the login on Local while Work stays the default").of([scene("agents-local").window().id("nav-local")]),
            part("See one email on two machines, an API key and a login without an email").of([scene("agents-antigravity").window().id("nav-antigravity")]),
            part("Read the login details in a narrow window").of([scene("agents-local-small").window().id("nav-local-small")]),
            part("Compare machine logins in a narrow window").of([scene("agents-antigravity-small").window().id("nav-antigravity-small")]),
        ]),
    ])
}

fn preferences() -> Part {
    section("Settings for one agent").id("preferences").of([
        says("Keep one settings row above the logins. Its second line shows how the hub assigns new chats. Open the row to change the default or adjust settings that apply to every account for that agent."),
        says("With room for two columns, the login list scrolls under the fixed row. Selecting the row opens settings in place of account details. With one column, open settings on a page with a way back to the agent."),
        grid(4).gap(Space::XXLarge).of([
            part("See Automatic while inspecting a login").of([scene("settings-agents-automatic").window().id("nav-auto-home")]),
            part("Open Claude Code settings").of([scene("agents-automatic-settings").window().id("nav-auto")]),
            part("Keep the settings row in reach at the end of ten hub logins").of([scene("agents-end").window().id("nav-end")]),
            part("Open settings in a narrow window").of([scene("agents-settings-small").window().id("nav-settings-small")]),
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
            part("Open Work when it’s the default").of([scene("settings-agents").window().id("nav-home")]),
            part("Check Personal while Work stays the default").of([scene("agents-personal").window().id("nav-personal")]),
            part("See when the default login expires").of([scene("agents-blocked").window().id("nav-blocked")]),
            part("Keep Work in the list when it’s the only login").of([scene("settings-agents-none-found").window().id("nav-single")]),
            part("Open settings beside the same login").of([scene("agents-single-settings").window().id("nav-single-settings")]),
            part("Start with the list even with one login").of([scene("agents-single-small").window().id("nav-single-small")]),
        ]),
    ])
}

fn narrow() -> Part {
    section("With less room").id("narrow").of([
        says("When the list and details no longer fit together, use Hub logins as the first column heading and keep Machine logins below it. The whole row opens the account. The back button names the agent and returns to its list."),
        grid(4).gap(Space::XXLarge).of([
            part("Compare both limits alongside the login status").of([scene("agents-medium").window().id("nav-home-narrow")]),
            part("Move status under the name and keep both limits").of([scene("agents-small").window().id("nav-home-small")]),
            part("Open Personal").of([scene("agents-personal-small").window().id("nav-personal-small")]),
            part("Keep Personal and its expiry date above the form").of([scene("agents-renew-small").window().id("nav-renew-small")]),
        ]),
    ])
}

fn defaults() -> Part {
    section("Where new chats go").id("defaults").of([
        says("Offer accounts with a usable login. For Claude Code, offer Automatic first and explain how it chooses an account for each new chat. Existing chats keep their accounts. Flag an unavailable default in the settings row and explain how to recover in the details."),
        grid(4).gap(Space::XXLarge).of([
            part("See the default and Claude Code’s two switches together").of([scene("settings-agents-menu").window().id("nav-settings")]),
            part("Compare the week left on each account").of([scene("settings-agents-default-picker").window().id("nav-picker")]),
            part("See the summary change after choosing Personal").of([scene("agents-changed").window().id("nav-changed")]),
            part("Renew Work or choose another default").of([scene("agents-blocked-settings").window().id("nav-blocked-settings")]),
        ]),
    ])
}

fn connect() -> Part {
    section("Connect an account").id("connect").of([
        says("Connect account starts the sign-in for the active tab. The first connection becomes that agent’s default. Forms share the page background. Give the command and fields their own fills."),
        grid(4).gap(Space::XXLarge).of([
            part("Before the first connection").of([scene("agents-empty").window().id("nav-empty")]),
            part("Connect Claude Code with a token").of([scene("agents-first").window().id("nav-first")]),
            part("Wait for the first usage report").of([scene("agents-unknown").window().id("nav-unknown")]),
            part("Add another account beside the list").of([scene("agents-connect").window().id("nav-connect")]),
        ]),
    ])
}

fn per_agent() -> Part {
    section("Which settings apply").id("per-agent").of([
        says("Use models that need usage credits starts off. On Claude Pro, that leaves Fable out of the pickers and levels. The hub can read the plan only from a machine login."),
        says("Move Skip Claude’s safety checks from General to Claude Code settings. Keep the hub’s saved choice for Claude Code. The switch starts off on a new hub and is available before the first account connects."),
        says("With Skip Claude’s safety checks on, the hub can approve tool requests only from Claude Code chats with full access. Questions and plans still wait for a person, as does every request in plan mode."),
        says("For Codex, choose a specific account for new chats. Antigravity uses machine logins and has no default to pick."),
        grid(4).gap(Space::XXLarge).of([
            part("Before connecting a Claude Code account").of([scene("agents-empty-settings").window().id("nav-empty-settings")]),
            part("Allow Claude Code to run flagged commands with full access").of([scene("agents-skip-checks").window().id("nav-settings-on")]),
            part("See which ChatGPT account new Codex chats use").of([scene("agents-team").window().id("nav-team")]),
            part("Choose between two ChatGPT accounts").of([scene("agents-team-picker").window().id("nav-team-picker")]),
        ]),
    ])
}

fn codex() -> Part {
    section("Sign in with ChatGPT").id("codex").of([
        says("Connect account on the Codex tab starts ChatGPT sign-in directly. Show each step in the account area. Continue with ChatGPT opens the browser. Choose an account and workspace and allow Roundhouse to use the plan."),
        says("Return to Roundhouse and choose Got it to open the connected account. If you decline access, you can try again. Cancel closes the sign-in form. To renew, choose Renew in account details and sign in to the same account and workspace so existing chats stay connected."),
        grid(3).gap(Space::XXLarge).of([
            part("Connect the first ChatGPT account").of([scene("plan-connect").window().id("nav-codex-first")]),
            part("Wait for the browser").of([scene("settings-pages/chatgpt-browser").id("nav-waiting")]),
            part("Try again after declining access").of([scene("settings-pages/chatgpt-declined").id("nav-declined")]),
            part("Confirm the connection").of([scene("settings-pages/chatgpt-connected").id("nav-confirmed")]),
            part("Check the plan").of([scene("plan-connected").window().id("nav-plan")]),
            part("Renew with the same account and workspace").of([scene("plan-renew").window().id("nav-reauthorize")]),
        ]),
    ])
}

fn chat_usage() -> Part {
    section("Check ChatGPT usage in a chat").id("in-chat").of([
        says("Hover over the context meter in the composer. Manage usage opens ChatGPT settings."),
        scene("plan-usage").window().ring(459, 724, 296, 78).id("chat"),
        part("Under the account name").width(300).of([frame("usage", client_ui::on_boards::chatgpt_usage())]),
    ])
}

fn reserves() -> Part {
    section("Weekly reserve").id("reserve").of([
        says("Show what’s left and when the limit resets. Preview a reserve before saving it. Once the account reaches its reserve, Automatic stops assigning new chats to it."),
        grid(4).gap(Space::XXLarge).of([
            part("Set aside a quarter of the week on Work").of([scene("agents-reserve-preview").window().id("nav-reserve-preview")]),
            part("See the saved amount beside the usage bar").of([scene("agents-saved").window().id("nav-saved")]),
            part("Personal has started using its reserve").of([scene("settings-agents-in-reserve").window().id("nav-low")]),
            part("Show the amount even in a narrow window").of([scene("agents-low-small").window().id("nav-low-small")]),
        ]),
    ])
}

fn logins() -> Part {
    section("Manage a login").id("logins").of([
        says("Renew takes the place of the account details. Cancel returns to the same account. Disconnect asks for confirmation. Machine logins stay on their machines, so the hub can only show their details."),
        grid(3).gap(Space::XXLarge).of([
            part("Renew Personal without losing the list").of([scene("settings-agents-renewing").window().id("nav-renew")]),
            part("Confirm before disconnecting Personal").of([scene("settings-agents-disconnect").window().id("nav-disconnect")]),
            part("Reconnect an account the hub remembers").of([scene("agents-disconnected").window().id("nav-disconnected")]),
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
