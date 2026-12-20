use gpui_kit::{Context, Div, InteractiveElement as _, Window, actions};

use crate::selection::Way;

actions!(transcript, [StepBack, StepOn, SelectStepBack, SelectStepOn]);

pub trait Steps: Sized + 'static {
    /// Steps to the stop before where it's read, or the one after.
    fn step(&mut self, way: Way, cx: &mut Context<Self>);

    /// Back to the one before it, or to the start of the one it's in.
    fn select_step(&mut self, way: Way, window: &mut Window, cx: &mut Context<Self>);
}

pub(crate) fn with_step_keys<V: Steps>(view: Div, cx: &mut Context<V>) -> Div {
    view.on_action(cx.listener(|view: &mut V, _: &StepBack, _, cx| view.step(Way::Back, cx)))
        .on_action(cx.listener(|view: &mut V, _: &StepOn, _, cx| view.step(Way::On, cx)))
        .on_action(cx.listener(|view: &mut V, _: &SelectStepBack, window, cx| view.select_step(Way::Back, window, cx)))
        .on_action(cx.listener(|view: &mut V, _: &SelectStepOn, window, cx| view.select_step(Way::On, window, cx)))
}
