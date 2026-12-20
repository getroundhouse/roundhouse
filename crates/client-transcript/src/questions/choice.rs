use protocol::capability::asking::QuestionAnswer;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Choice {
    /// In the options' order, so the answer reads in the order the agent offered them.
    picked: Vec<usize>,
    other: bool,
}

impl Choice {
    /// With one answer allowed, choosing an option replaces whatever was chosen, a typed answer included. With
    /// several, choosing one again takes it back.
    pub(crate) fn pick(&mut self, option: usize, multiple: bool) {
        if !multiple {
            self.picked = vec![option];
            self.other = false;
        } else if let Some(at) = self.picked.iter().position(|&picked| picked == option) {
            self.picked.remove(at);
        } else {
            let at = self.picked.partition_point(|&picked| picked < option);
            self.picked.insert(at, option);
        }
    }

    /// Text there is chosen, and with one answer allowed it replaces a chosen option. Clearing it takes it back.
    pub(crate) fn typed(&mut self, has_text: bool, multiple: bool) {
        if has_text && !multiple {
            self.picked.clear();
        }
        self.other = has_text;
    }

    /// Leaves what's typed as it is.
    pub(crate) fn take_back_options(&mut self) {
        self.picked.clear();
    }

    pub(crate) fn toggle_typed(&mut self, has_text: bool) {
        self.other = !self.other && has_text;
    }

    /// The options, in order, and whether what's typed counts.
    pub(crate) fn kept(&self) -> (&[usize], bool) {
        (&self.picked, self.other)
    }

    /// Leaving out an option the question doesn't have.
    pub(crate) fn from_kept(picked: impl IntoIterator<Item = usize>, other: bool, options: usize) -> Self {
        let mut picked: Vec<usize> = picked.into_iter().filter(|&option| option < options).collect();
        picked.sort_unstable();
        picked.dedup();
        Self { picked, other }
    }

    pub(crate) fn has(&self, option: usize) -> bool {
        self.picked.contains(&option)
    }

    pub(crate) fn other(&self) -> bool {
        self.other
    }

    /// What's typed has to be more than space.
    pub(crate) fn answer(&self, typed: &str) -> Option<QuestionAnswer> {
        let picked: Vec<u32> = self.picked.iter().filter_map(|&option| u32::try_from(option).ok()).collect();
        let typed = Some(typed.trim()).filter(|typed| self.other && !typed.is_empty()).map(str::to_string);
        let answer = QuestionAnswer { picked, typed };
        (!answer.is_empty()).then_some(answer)
    }
}

/// Going round to the start, or `from` itself if it's the only one. `None` once everything has an answer.
pub(super) fn next_unanswered<T>(questions: &[T], from: usize, answered: impl Fn(&T) -> bool) -> Option<usize> {
    let count = questions.len();
    (1..=count).map(|step| (from + step) % count).find(|&at| !answered(&questions[at]))
}

#[cfg(test)]
mod tests {
    use proptest::collection::vec;
    use proptest::prelude::*;
    use proptest::test_runner::{Config, RngSeed};
    use protocol::capability::asking::{Question, QuestionAnswer};

    use super::{Choice, next_unanswered};

    fn colors() -> Question {
        protocol::fixtures::question("Colors?", &["Red", "Green", "Blue"], true)
    }

    fn said(choice: &Choice, typed: &str) -> Option<String> {
        let answer = choice.answer(typed)?;
        Some(colors().said(&answer).collect::<Vec<_>>().join(", "))
    }

    #[test]
    fn one_answer_replaces_and_several_toggle_in_the_options_order() {
        let mut one = Choice::default();
        one.pick(0, false);
        one.pick(2, false);
        assert_eq!(one.answer(""), Some(QuestionAnswer { picked: vec![2], typed: None }));

        let mut several = Choice::default();
        several.pick(2, true);
        several.pick(0, true);
        several.pick(1, true);
        several.pick(1, true);
        assert_eq!(said(&several, "").as_deref(), Some("Red, Blue"));
        several.pick(0, true);
        several.pick(2, true);
        assert_eq!(several.answer(""), None, "chose some, then took them all back");
    }

    #[test]
    fn typing_replaces_one_answer_and_joins_several() {
        let mut one = Choice::default();
        one.pick(1, false);
        one.typed(true, false);
        assert!(!one.has(1));
        assert_eq!(one.answer("  Teal "), Some(QuestionAnswer { picked: Vec::new(), typed: Some("Teal".into()) }));
        one.pick(0, false);
        assert!(!one.other(), "an option chosen after typing replaces what's typed");
        assert_eq!(said(&one, "Teal").as_deref(), Some("Red"));

        let mut several = Choice::default();
        several.pick(1, true);
        several.typed(true, true);
        assert_eq!(said(&several, "Teal").as_deref(), Some("Green, Teal"));
        several.typed(false, true);
        assert_eq!(said(&several, "").as_deref(), Some("Green"));
    }

    #[test]
    fn only_space_typed_isnt_an_answer() {
        let mut choice = Choice::default();
        choice.typed(true, false);
        assert_eq!(choice.answer("   "), None);
    }

    #[test]
    fn a_typed_answer_can_be_taken_back_and_chosen_again() {
        let mut several = Choice::default();
        several.typed(true, true);
        several.toggle_typed(true);
        assert!(!several.other());
        several.toggle_typed(true);
        assert!(several.other());
        several.toggle_typed(false);
        several.toggle_typed(false);
        assert!(!several.other(), "nothing typed, so nothing to choose");
    }

    fn some_answered() -> impl Strategy<Value = (Vec<Option<String>>, usize)> {
        vec(proptest::option::of("[a-z]{1,3}"), 0..8).prop_flat_map(|answered| {
            let from = 0..answered.len().max(1);
            (Just(answered), from)
        })
    }

    proptest! {
        #![proptest_config(Config { rng_seed: RngSeed::Fixed(1), failure_persistence: None, ..Config::default() })]

        #[test]
        fn the_next_is_the_first_without_an_answer_going_round((answered, from) in some_answered()) {
            match next_unanswered(&answered, from, Option::is_some) {
                None => prop_assert!(answered.iter().all(Option::is_some)),
                Some(next) => {
                    prop_assert!(answered[next].is_none());
                    let between = (1..answered.len()).map(|step| (from + step) % answered.len()).take_while(|&at| at != next);
                    for at in between {
                        prop_assert!(answered[at].is_some(), "{at} comes first and has no answer");
                    }
                }
            }
        }
    }
}
