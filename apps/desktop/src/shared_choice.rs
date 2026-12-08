use gpui_kit::assets::IconName as Lucide;
use gpui_kit::{AnyElement, App, Global, IntoElement as _};

pub(crate) struct Chosen<T>(T);

impl<T: 'static> Global for Chosen<T> {}

pub(crate) fn chosen<T: Copy + Default + 'static>(cx: &App) -> T {
    cx.try_global::<Chosen<T>>().map_or_default(|chosen| chosen.0)
}

/// Makes `choice` the one chosen, unless it already is, so what's told of a choice hears only of one that changed it.
pub(crate) fn choose<T: Copy + Default + PartialEq + 'static>(choice: T, cx: &mut App) {
    if chosen::<T>(cx) != choice {
        cx.set_global(Chosen(choice));
    }
}

pub trait OnASwitch: Copy + Default + PartialEq + 'static {
    /// In the order the switch shows them.
    const ALL: &'static [Self];

    fn id(self) -> &'static str;

    fn name(self) -> &'static str;

    fn icon(self) -> Lucide;
}

pub(crate) fn switch<T: OnASwitch>(cx: &App) -> AnyElement {
    switch_of(T::ALL, chosen::<T>(cx)).into_any_element()
}

pub(crate) fn switch_of<T: OnASwitch>(choices: &[T], showing: T) -> look::Switch {
    switch_with(choices, showing, choose)
}

pub(crate) fn switch_with<T: OnASwitch>(
    choices: &[T],
    showing: T,
    picked: impl Fn(T, &mut App) + Clone + 'static,
) -> look::Switch {
    (choices.iter().copied()).fold(look::switch(look::SwitchKind::Tracked), |switch, choice| {
        let picked = picked.clone();
        switch.icon(choice.id(), choice.icon(), choice.name(), choice == showing, move |_, cx| picked(choice, cx))
    })
}
