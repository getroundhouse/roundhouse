use super::{A_WEEK, AtZero, Limit, Standing};
use crate::model::{ModelName, Reserve};

/// What any agent under an account last heard of its limits, shortest window first. The hub places chats by these
/// rules, and a client says them by the same.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits<'a>(pub &'a [Limit]);

impl<'a> Limits<'a> {
    /// The limit a reserve is kept of and a new chat is placed by: the account's own share of seven days. `None`
    /// until an agent has heard it, and once it has started again, by the clock of whoever asks.
    pub fn week(self, now_ms: i64) -> Option<&'a Limit> {
        self.0
            .iter()
            .filter(|limit| limit.left_percent().is_some())
            .find(|limit| limit.is_the_accounts(A_WEEK))
            .filter(|week| week.current(now_ms))
    }

    /// The one or two to show for a chat on `model`, the primary first, of those there's a share left to show for:
    /// the primary and secondary its model spends from. With no chat, or a model no limit names, they're the primary
    /// with the least left and the secondary that covers what it does, under the same heading. With none said to be
    /// either, as from a worker that doesn't say, they're the first two as the hub lists them.
    pub fn watched(self, model: Option<&ModelName>, now_ms: i64) -> Vec<&'a Limit> {
        let shown = || self.0.iter().filter(|limit| limit.current(now_ms) && limit.left_percent().is_some());
        let said: Vec<&Limit> = shown().filter(|limit| limit.standing != Standing::Other).collect();
        if said.is_empty() {
            return shown().take(2).collect();
        }
        let spent_from = |limit: &&&Limit| model.is_some_and(|model| limit.covers_model(model));
        let the_models: Vec<&Limit> = said.iter().filter(spent_from).copied().collect();
        let among = if the_models.is_empty() { said } else { the_models };
        let of = |standing| among.iter().copied().filter(move |limit| limit.standing == standing);
        let least = |standing| of(standing).min_by_key(|limit| limit.left_percent());
        let primary = least(Standing::Primary);
        let beside = |primary: &Limit, limit: &Limit| limit.covers == primary.covers && limit.group == primary.group;
        let secondary = match primary {
            Some(primary) => of(Standing::Secondary).find(|limit| beside(primary, limit)),
            None => least(Standing::Secondary),
        };
        primary.into_iter().chain(secondary).collect()
    }

    /// Those that keep the account's chats from going on just now.
    pub fn used_up(self, now_ms: i64) -> impl Iterator<Item = &'a Limit> {
        let spent = |limit: &&Limit| limit.at_zero == AtZero::Stops && limit.left_percent() == Some(0);
        self.0.iter().filter(move |limit| limit.current(now_ms)).filter(spent)
    }

    /// Never, for an account that reserves none, or whose week nobody has heard.
    pub fn in_reserve(self, reserve: Option<Reserve>, now_ms: i64) -> bool {
        match (reserve, self.week(now_ms).and_then(Limit::left_percent)) {
            (Some(reserve), Some(left)) => reserve.reached_at(left),
            _ => false,
        }
    }
}
