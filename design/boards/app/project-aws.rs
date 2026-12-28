// How a project gets an AWS role, where each part of it is set, and what shows when AWS refuses it.
use board::prelude::*;
use client_ui::on_boards::{AddressState, AwsPage, AwsRequest, RoleState, Service};

fn project(id: &'static str, service: Service) -> Part {
    holder(id, client_ui::on_boards::aws_window(AwsPage::Project(service))).of([scene("settings-project-general").cut(0, 0, 290, 507), scene("settings-project-general").cut(0, 507, 290, 313)])
}

fn aws(id: &'static str, state: RoleState) -> Part {
    project(id, Service::Aws(state))
}

fn on_local(id: &'static str) -> Part {
    holder(id, client_ui::on_boards::aws_window(AwsPage::Local)).of([
        scene("settings-local-alone").cut(0, 0, 290, 507),
        scene("settings-local-alone").cut(0, 507, 290, 313),
        scene("settings-local-alone").cut(290, 0, 388, 860),
    ])
}

fn services(id: &'static str, state: AddressState) -> Part {
    holder(id, client_ui::on_boards::aws_window(AwsPage::Services(state))).of([scene("settings-project-general").cut(0, 0, 290, 507), scene("settings-hub-general").cut(0, 507, 290, 313)])
}

fn pane(id: &'static str, chat: Part) -> Part {
    stack()
        .id(id)
        .width(784)
        .fill(Color::pane())
        .ink(Color::text())
        .of([chat.pad_x(Space::XXLarge).pad_y(Space::XLarge).gap(Space::Large)])
}

fn asks(id: &'static str, request: AwsRequest) -> Part {
    reuse(id, frame("request", client_ui::on_boards::aws_approval(request)))
}

fn step(id: &'static str, icon: Lucide, words: &'static str) -> Part {
    frame(id, client_transcript::call_line(id, icon, words))
}

fn credentials() -> Part {
    section("The Credentials page").id("credentials").of([
        says("A tab has a warning mark when its service needs attention, since you see one at a time. The GitHub account is the same choice as today, moved here from General. Git settings opens the hub’s accounts."),
        across().gap(Space::XXLarge).align(Align::Start).of([
            part("The AWS tab").of([aws("aws-tab", RoleState::Works)]),
            part("The GitHub tab").of([project("github-tab", Service::GitHub)]),
        ]),
    ])
}

fn local() -> Part {
    section("On Local").id("local").of([
        says("Local workspaces use the machine’s AWS login until you choose Project roles, next to the same choice for GitHub. Projects without a role keep the machine’s login. If a role stops working, workspaces using it get an error, never the machine’s login."),
        part("Local’s Credentials tab").of([on_local("local-credentials")]),
    ])
}

fn agent() -> Part {
    section("Ask an agent").id("agent").of([
        says("Set up with an agent drafts a prompt in a new workspace, so you can say what access it needs. The agent works in the project’s infrastructure code. It asks you twice, since AWS reads the hub’s keys before it accepts the identity provider."),
        across().gap(Space::XXLarge).align(Align::Start).of([
            part("Before it creates the identity provider").of([pane(
                "address",
                stack().of([
                    frame(
                        "prompt",
                        client_transcript::on_boards::yours("Set up AWS access for this project, with read access to CloudWatch logs and the staging S3 buckets."),
                    ),
                    step("read", Lucide::FileText, "Read infra/main.tf and the project’s settings"),
                    asks("address", AwsRequest::Address),
                ]),
            )]),
            part("Once the role exists").of([pane(
                "role",
                stack().of([step("apply", Lucide::Terminal, "Created the identity provider and role with Terraform"), asks("role", AwsRequest::Role)]),
            )]),
        ]),
        says("The first turns on the hub’s public address, and the second saves the project’s AWS role and region. Roundhouse writes everything but the reason. It can’t read the role’s policies, so it says so."),
    ])
}

fn by_hand() -> Part {
    section("Enter a role yourself").id("by-hand").of([
        says("In your AWS account has the two things to make there. Copy policy gives the whole trust policy, with this hub and project filled in, and the account too once there’s a role. Saving a role turns AWS on for the project. Clearing it and saving turns AWS off."),
        across().gap(Space::XXLarge).align(Align::Start).of([
            part("Before there’s a role").of([aws("empty", RoleState::Empty)]),
            part("Before you save").of([aws("typed", RoleState::Typed)]),
        ]),
    ])
}

fn problems() -> Part {
    section("When agents can’t use the role").id("problems").of([
        says("Roundhouse tries the role when you save it and when you choose Test connection. Keep a role AWS refuses, so you can fix the AWS side and test again."),
        across().gap(Space::XXLarge).align(Align::Start).of([
            part("AWS refuses the role").of([aws("refused", RoleState::Refused)]),
            part("Someone turned off the hub’s address").of([aws("address-off", RoleState::AddressOff)]),
        ]),
    ])
}

fn hub_services() -> Part {
    section("Roundhouse Link").id("link").of([
        says("The page says once what all these services have in common. They run outside your infrastructure, Roundhouse can’t read the traffic, and it keeps very little. Each row then says only what that service does. The switch shows what you chose, and what’s under it says whether it works. The hub checks by requesting its address. Turning it back on brings back the same address, so AWS needs no change. A project’s page shows the same progress and errors when you turn it on there."),
        across()
            .gap(Space::XXLarge)
            .align(Align::Start)
            .of([part("Off").of([services("off", AddressState::Off)]), part("On").of([services("on", AddressState::On)])]),
        across().gap(Space::XXLarge).align(Align::Start).of([
            part("While it’s turning on").of([services("turning-on", AddressState::TurningOn)]),
            part("No certificate").of([services("failed", AddressState::Failed)]),
        ]),
        across().gap(Space::XXLarge).align(Align::Start).of([
            part("On, but nothing gets through").of([services("unreachable", AddressState::Unreachable)]),
            part("Roundhouse has blocked it").of([services("blocked", AddressState::Blocked)]),
        ]),
        part("When the hub’s machine names other relays").of([services("other-relays", AddressState::OtherRelays)]),
        says("Relays are here so you can see the hub uses them. The switch can’t be changed until you can choose relays in Settings (#3081). Letting MCP clients control the hub’s agents (#3956) could go here later."),
    ])
}

pub fn project_aws() -> Board {
    board("AWS access for a project").status(Status::Ready).of([
        says("Choose an IAM role for a project and its agents can use AWS with no static credentials. An agent can set it up, and you approve what it changes in Roundhouse."),
        credentials(),
        agent(),
        by_hand(),
        problems(),
        local(),
        hub_services(),
    ])
}
