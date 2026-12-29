use client_core::{ClientError, Data};
use client_ui::{QueryHandle, use_query, use_subscription};
use gpui_kit::component::input::InputState;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{
    App, Div, Entity, InteractiveElement as _, IntoElement as _, ParentElement as _, Role,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, div, px,
};
use look::{ButtonKind, ControlSize, Lined as _, Space};
use protocol::client::aws::{AwsClient, RoleTest, SaveAwsRole};
use protocol::model::{AwsRole, ProjectId};

use super::super::field::setting_field;
use super::super::project::{Manage, ProjectAction};
use super::super::roundhouse_link::PublicAddress;
use super::super::{Within, provider_rows, rows};
use super::page::about;
use super::role_draft::{Mistake, RoleDraft};
use super::{address, manual_setup};
use crate::waiting_line::waiting_line;

/// The person says what access agents need after it.
const SET_UP: &str =
    "Set up AWS access for this project. Roundhouse’s get_project tool says what AWS needs. Agents need ";

const FIX: &str =
    "AWS refuses this project’s role. Roundhouse’s get_project tool says why. Find out what’s wrong and fix it.";

/// As wide as an ARN with a name of a usual length.
const FIELD: gpui_kit::Pixels = px(400.0);

/// A project's role, whether agents can use it, and what someone is changing.
pub(super) struct Access {
    project: ProjectId,
    /// Whether the hub has said what the role is.
    is_read: bool,
    role: Option<AwsRole>,
    /// Asked once there's a role and an address, and again as either changes.
    test: Option<QueryHandle<RoleTest>>,
    address: PublicAddress,
    draft: Entity<RoleDraft>,
    api: AwsClient,
    connected: bool,
    can_save: bool,
    /// Whether someone opened or closed Manual setup, which opens by itself when AWS refuses the role.
    manual_setup: Entity<Option<bool>>,
    field_width: gpui_kit::Pixels,
}

impl Access {
    /// `None` on a hub that doesn't say what a project's role is.
    pub(super) fn read(
        key: &str,
        within: &Within,
        project: &ProjectId,
        connected: bool,
        address: PublicAddress,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Self> {
        let list = use_subscription(format!("{key}-projects"), within.projects.summaries(), window, cx).current();
        let list = list.ok().flatten();
        let listed = list.as_ref().and_then(|list| list.value.projects.iter().find(|listed| listed.id == *project));
        // Goes at client protocol 8. It can save a role, which nothing would then show or turn off.
        if listed.is_some_and(|listed| listed.aws.is_none()) {
            return None;
        }
        let role = listed.and_then(|listed| listed.aws.as_ref()?.role.clone());
        let (is_read, saved) = (listed.is_some(), role.as_ref());
        let draft = window.use_keyed_state(format!("{key}-role"), cx, |window, cx| RoleDraft::new(saved, window, cx));
        draft.update(cx, |draft, cx| draft.follow(saved, window, cx));
        let test = saved.zip(address.hostname()).map(|(AwsRole { arn, region }, hostname)| {
            let key = format!("{key}-test-{arn}-{}-{hostname}", region.as_str());
            use_query(key, within.aws.test_role(project.clone()), window, cx)
        });
        let saving = draft.read(cx).save.status(cx).is_waiting();
        Some(Self {
            project: project.clone(),
            connected,
            can_save: connected && is_read && !saving && !draft.read(cx).is_behind(saved),
            is_read,
            role,
            test,
            address,
            draft,
            api: within.aws.clone(),
            manual_setup: window.use_keyed_state(format!("{key}-manual-setup"), cx, |_, _| None),
            field_width: FIELD.min(within.width * 0.5),
        })
    }

    /// Why the role doesn't work, from when it was last tried. The connection's own state says when the hub is away.
    fn refusal(&self, cx: &App) -> Option<String> {
        match self.test.as_ref()?.read(cx) {
            Data::Ready(RoleTest::Fails(why)) => Some(why.clone()),
            Data::Waiting
            | Data::Failed(rrpc::Error::Disconnected)
            | Data::Ready(RoleTest::Works | RoleTest::Unknown) => None,
            Data::Failed(error) => Some(format!("Couldn’t test this role. {}", ClientError::from(*error))),
        }
    }

    pub(super) fn needs_a_look(&self, cx: &App) -> bool {
        let address = self.address.is_off() || self.address.is_broken();
        self.role.is_some() && (address || self.refusal(cx).is_some())
    }

    pub(super) fn draw(self, manage: &Manage, window: &mut Window, cx: &mut App) -> Div {
        let refusal = self.refusal(cx);
        let is_open = self.manual_setup.read(cx).unwrap_or(refusal.is_some());
        let refusal = refusal.map(|why| {
            let line = rows::problem(why.clone(), window, cx).flex_1().min_w_0().id("aws-refused").role(Role::Status);
            let refused = matches!(self.test.as_ref().map(|test| test.read(cx)), Some(Data::Ready(RoleTest::Fails(_))));
            let fix = refused.then(|| self.agent("fix-aws", "Fix with an agent", FIX, manage, cx));
            h_flex().gap(Space::Large).child(line.aria_label(why).test_support()).children(fix)
        });
        let (role, hostname) = (self.role.as_ref(), self.address.hostname());
        let needs = address::needs(&self.address, role.is_some(), window, cx);
        // It keeps a saved role from working, and otherwise matters only to someone setting one up.
        let (stops_the_role, needed_first) = if role.is_some() { (needs, None) } else { (None, needs) };
        let page = v_flex()
            .gap(Space::Small)
            .child(self.about(manage, window, cx))
            .children(stops_the_role)
            .children(refusal)
            .child(self.role(window, cx));
        if role.is_some() && hostname.is_none() {
            return page;
        }
        let page = page.child(manual_setup::button(&self.manual_setup, is_open));
        if !is_open {
            return page;
        }
        let values = hostname.map(|hostname| manual_setup::values(hostname, &self.project, role, window, cx));
        page.child(v_flex().gap(Space::Medium).pb(Space::Large).line_under(cx).children(needed_first).children(values))
    }

    fn about(&self, manage: &Manage, window: &Window, cx: &App) -> Div {
        let about = about("Agents assume an IAM role, with no static credentials.", window, cx);
        if self.role.is_none() {
            return about.child(self.agent("set-up-aws", "Set up with an agent", SET_UP, manage, cx));
        }
        let testing = self.test.as_ref().is_some_and(|test| test.is_reading(cx));
        let works = self.test.as_ref().is_some_and(|test| *test.read(cx) == Data::Ready(RoleTest::Works));
        let status = match (testing, works) {
            (true, _) => Some(("Testing…", waiting_line("Testing…", cx))),
            (false, true) => Some(("Connected", provider_rows::status("Connected", window, cx))),
            (false, false) => None,
        };
        let status = status
            .map(|(said, line)| line.id("aws-status").role(Role::Status).aria_label(said).test_support().flex_none());
        let test = look::button("test-aws", ButtonKind::Outlined, ControlSize::Regular, "Test connection");
        about.children(status).child(self.tests(test.off(testing || self.test.is_none())))
    }

    fn agent(
        &self,
        id: &'static str,
        words: &'static str,
        prompt: &'static str,
        manage: &Manage,
        cx: &App,
    ) -> look::Button {
        // Save is the main button while there's something to save.
        let kind = if self.draft.read(cx).is_changed(cx) { ButtonKind::Outlined } else { ButtonKind::Main };
        let (manage, project) = (manage.clone(), self.project.clone());
        look::button(id, kind, ControlSize::Regular, words)
            .off(!self.connected)
            .on_click(move |_, window, cx| manage(ProjectAction::Draft(project.clone(), prompt), window, cx))
    }

    fn tests(&self, button: look::Button) -> look::Button {
        let Some(test) = self.test.clone() else { return button };
        button.on_click(move |_, _, cx| test.refresh(cx))
    }

    fn role(&self, window: &Window, cx: &App) -> Div {
        let draft = self.draft.read(cx);
        let field =
            |name: &'static str, id: &'static str, text: &Entity<InputState>, mistake: Mistake, why: &'static str| {
                let field = setting_field(name, id, text).off(!self.is_read);
                let field = if draft.mistake == Some(mistake) { field.correction(why) } else { field };
                div().w(self.field_width).child(field)
            };
        let arn = field("IAM role", "aws-role", &draft.arn, Mistake::NotARole, "Not a role ARN");
        let region = field("Region", "aws-region", &draft.region, Mistake::NotARegion, "Not a region");
        v_flex()
            .child(rows::setting("IAM role", "Every agent in this project can use it.", arn, window, cx))
            .child(rows::setting("Region", "The default for the AWS CLI and SDKs.", region, window, cx))
            .children(draft.is_changed(cx).then(|| self.unsaved(window, cx)))
    }

    fn unsaved(&self, window: &Window, cx: &App) -> Div {
        let (draft, role) = (self.draft.clone(), self.role.clone());
        let discard = look::button("discard-aws-role", ButtonKind::Quiet, ControlSize::Regular, "Discard")
            .on_click(move |_, window, cx| draft.update(cx, |draft, cx| draft.start_from(role.as_ref(), window, cx)));
        let (draft, api, command) = (self.draft.clone(), self.api.clone(), self.draft.read(cx).save.clone());
        let (project, expected) = (self.project.clone(), self.role.clone());
        let save = look::button("save-aws-role", ButtonKind::Main, ControlSize::Regular, "Save")
            .off(!self.can_save)
            .on_click(move |_, _, cx| match draft.read(cx).role(cx) {
                Ok(role) => {
                    let edit = SaveAwsRole { project: project.clone(), expected: expected.clone(), role };
                    command.start("save the AWS role", api.save_role(edit), cx);
                }
                Err(mistake) => draft.update(cx, |draft, cx| {
                    draft.mistake = Some(mistake);
                    cx.notify();
                }),
            });
        let draft = self.draft.read(cx);
        let words = match draft.save.status(cx).failure() {
            Some(why) => {
                rows::problem(why.to_owned(), window, cx).id("aws-role-refused").test_support().into_any_element()
            }
            None if draft.is_behind(self.role.as_ref()) => {
                rows::small("Saved role changed. Discard to reload.", window, cx).into_any_element()
            }
            None => rows::small("Unsaved changes", window, cx).into_any_element(),
        };
        let words = div().flex_1().min_w_0().child(words);
        h_flex().pt(Space::Large).gap(Space::Small).child(words).child(discard).child(save)
    }
}
