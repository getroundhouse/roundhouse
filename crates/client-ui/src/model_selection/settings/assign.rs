use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{AppContext as _, Context, Div, ParentElement as _, Styled as _, Window, px};
use look::{ButtonKind, ControlSize, KeyKind, Lined as _, Space};
use protocol::model_scale::ModelChoice;
use protocol::prompt::ModelSelection;

use super::super::picker::{detail, grow};
use super::super::{Decision, Picker, Target};
use super::changes::{Assignment, Plan};
use super::page::label;
use super::{Editor, Page};

fn choice(s: &ModelSelection) -> ModelChoice {
    ModelChoice { agent: s.agent, model: s.model.clone(), effort: s.effort.clone() }
}

impl Editor {
    pub(super) fn assignment_width(&self) -> gpui_kit::Pixels {
        if self.narrow() { self.width } else { self.width - px(226.0) - Space::XLarge.size() }
    }

    pub(super) fn assign(&mut self, action: Assignment, w: &mut Window, cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        let mut choices = self.all.clone();
        let previous = match &self.page {
            Page::Length(change) => Some(change.clone()),
            Page::Levels | Page::Detail | Page::Assign(..) | Page::Speeds => None,
        };
        let current = match action {
            Assignment::Edit(i, j) => Some(&self.prefs.levels[i].choices[j]),
            Assignment::New(_) => previous.as_ref().and_then(|l| l.choice.as_ref()),
            Assignment::Add(_) => None,
        };
        choices.current = current.map(|c| ModelSelection {
            agent: c.agent,
            model: c.model.clone(),
            effort: c.effort.clone(),
            speed: protocol::capability::settings::Speed::Standard,
        });
        let width = self.assignment_width();
        let rev = self.prefs.rev;
        let picker = cx.new(|cx| {
            let mut picker = Picker::new(choices, Target::Workspace, width, w, cx, move |decision, _, cx| {
                let _ = this.update(cx, |t, cx| {
                    if t.prefs.rev == rev {
                        t.finish_assignment(action, &decision, cx);
                    }
                });
            });
            picker.browse_levels = false;
            picker.assignment = Some(action);
            picker.reset();
            picker.focus(w, cx);
            picker
        });
        self.show(Page::Assign(picker, previous), cx);
    }

    fn finish_assignment(&mut self, action: Assignment, decision: &Decision, cx: &mut Context<Self>) {
        let Page::Assign(_, previous) = &self.page else { return };
        let picked = if let Decision::Apply(p) = decision { Some(choice(&p.selection)) } else { None };
        if let Some(mut length) = previous.clone() {
            if picked.is_some() {
                length.choice = picked;
            }
            self.show(Page::Length(length), cx);
            return;
        }
        self.show(Page::Detail, cx);
        if let Some(picked) = picked
            && action.plan(&self.prefs, &picked, &self.all).allowed
        {
            self.edit(cx, |p| {
                action.apply(p, picked);
            });
        }
    }
}

impl Picker {
    pub(in crate::model_selection) fn assignment_plan(&self) -> Option<Plan> {
        Some(self.assignment?.plan(self.choices.preferences()?, &choice(self.preview.as_ref()?), &self.choices))
    }

    pub(in crate::model_selection) fn assignment_content(
        &self,
        action: Assignment,
        search: Div,
        body: Div,
        w: &Window,
        cx: &Context<Self>,
    ) -> Div {
        let header = h_flex().gap(Space::Small).child(label(action.title(), w)).child(grow()).child(
            look::button("cancel-assignment", ButtonKind::Quiet, ControlSize::Small, "Cancel")
                .on_click(cx.listener(|t, _, w, cx| (t.finish)(Decision::Cancel, w, cx))),
        );
        let plan =
            self.assignment_plan().unwrap_or(Plan { allowed: false, note: String::new(), verb: "Choose".into() });
        let footer =
            h_flex().gap(Space::Small).line_over(cx).pt(Space::Medium).child(detail(plan.note, w, cx).flex_1()).child(
                look::button("apply-model", ButtonKind::Main, ControlSize::Regular, plan.verb)
                    .off(!plan.allowed)
                    .after(look::key(KeyKind::Plain, "enter"))
                    .on_click(cx.listener(|t, _, w, cx| t.apply(w, cx))),
            );
        v_flex().gap(Space::Medium).child(header).child(search).child(body).child(footer)
    }
}
