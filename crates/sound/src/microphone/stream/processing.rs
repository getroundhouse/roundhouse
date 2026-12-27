//! Choose a session mode and its matching audio unit together. Never switch units under a live recording.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Processing {
    Voice,
    Remote,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Input {
    BuiltIn,
    External,
}

impl Processing {
    /// Configure before activation when the choice is clear. Otherwise let iOS choose with all routes available.
    pub(super) fn initial(selected: Option<Input>, mut available: impl Iterator<Item = Input>) -> Self {
        match selected {
            Some(Input::External) => Self::Remote,
            None if available.any(|input| input == Input::External) => Self::Remote,
            Some(Input::BuiltIn) | None => Self::Voice,
        }
    }

    /// An accepted headset preference can leave the phone mic active until Remote I/O starts the handoff.
    pub(super) fn for_start(self, requested: Option<Input>, active: Option<Input>) -> Self {
        match requested.or(active) {
            Some(Input::External) => Self::Remote,
            Some(Input::BuiltIn) => Self::Voice,
            None => self,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Input::{BuiltIn, External};
    use super::Processing::{self, Remote, Voice};

    #[test]
    fn system_default_includes_a_choice_that_was_unplugged_before_opening() {
        assert_eq!(Processing::initial(None, [BuiltIn].into_iter()), Voice);
        let either = Processing::initial(None, [BuiltIn, External].into_iter());
        assert_eq!(either, Remote);
        assert_eq!(either.for_start(None, Some(External)), Remote);
        assert_eq!(either.for_start(None, Some(BuiltIn)), Voice);
        assert_eq!(Voice.for_start(None, Some(External)), Remote);
    }

    #[test]
    fn an_explicit_input_can_differ_from_the_route_at_activation() {
        let ports = [BuiltIn, External];
        let phone = Processing::initial(Some(BuiltIn), ports.into_iter());
        assert_eq!(phone, Voice);
        assert_eq!(phone.for_start(Some(BuiltIn), Some(External)), Voice);
        assert_eq!(phone.for_start(None, Some(External)), Remote);
        let headset = Processing::initial(Some(External), ports.into_iter());
        assert_eq!(headset, Remote);
        assert_eq!(headset.for_start(Some(External), Some(BuiltIn)), Remote);
        assert_eq!(headset.for_start(None, Some(BuiltIn)), Voice);
    }
}
