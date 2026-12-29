use client_ui::CommandHandle;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{App, AppContext as _, Context, Entity, Subscription, Window};
use protocol::model::{AwsRegion, AwsRole};

/// What someone has typed over the project's role, until they save it.
pub(super) struct RoleDraft {
    /// The role as it was when they started.
    started_from: Option<AwsRole>,
    pub(super) arn: Entity<InputState>,
    pub(super) region: Entity<InputState>,
    /// Which can't be saved as typed, until either changes.
    pub(super) mistake: Option<Mistake>,
    pub(super) save: CommandHandle,
    _edited: [Subscription; 2],
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Mistake {
    NotARole,
    NotARegion,
}

fn texts(role: Option<&AwsRole>) -> (String, String) {
    role.map_or_else(Default::default, |role| (role.arn.clone(), role.region.as_str().to_owned()))
}

impl RoleDraft {
    pub(super) fn new(saved: Option<&AwsRole>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut input = |text: String, example: &'static str| {
            cx.new(|cx| InputState::new(window, cx).default_value(text).placeholder(example))
        };
        let (arn, region) = texts(saved);
        let arn = input(arn, "arn:aws:iam::ACCOUNT_ID:role/NAME");
        let region = input(region, "us-east-1");
        let edited = [&arn, &region].map(|input| {
            cx.subscribe(input, |draft, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    draft.mistake = None;
                    cx.notify();
                }
            })
        });
        let save = CommandHandle::new(cx);
        Self { started_from: saved.cloned(), arn, region, mistake: None, save, _edited: edited }
    }

    /// Shows the role as it's saved now, unless someone has typed something else over what was.
    pub(super) fn follow(&mut self, saved: Option<&AwsRole>, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_behind(saved) && (!self.is_changed(cx) || self.role(cx) == Ok(saved.cloned())) {
            self.start_from(saved, window, cx);
        }
    }

    /// Whether the role was saved elsewhere since they started, so saving this would undo that unseen.
    pub(super) fn is_behind(&self, saved: Option<&AwsRole>) -> bool {
        self.started_from.as_ref() != saved
    }

    pub(super) fn start_from(&mut self, saved: Option<&AwsRole>, window: &mut Window, cx: &mut Context<Self>) {
        let (arn, region) = texts(saved);
        self.started_from = saved.cloned();
        self.arn.update(cx, |input, cx| input.set_value(arn, window, cx));
        self.region.update(cx, |input, cx| input.set_value(region, window, cx));
        self.mistake = None;
        // With it goes why the last one failed.
        self.save = CommandHandle::new(cx);
    }

    /// With no role, a region alone is nothing to save.
    pub(super) fn is_changed(&self, cx: &App) -> bool {
        self.role(cx) != Ok(self.started_from.clone())
    }

    /// `None` turns AWS off for the project.
    pub(super) fn role(&self, cx: &App) -> Result<Option<AwsRole>, Mistake> {
        let typed = |input: &Entity<InputState>| input.read(cx).value().trim().to_owned();
        let arn = typed(&self.arn);
        if arn.is_empty() {
            return Ok(None);
        }
        let region = AwsRegion::try_from(typed(&self.region)).map_err(|_| Mistake::NotARegion)?;
        let role = AwsRole { arn, region };
        if role.is_written_as_one() { Ok(Some(role)) } else { Err(Mistake::NotARole) }
    }
}
