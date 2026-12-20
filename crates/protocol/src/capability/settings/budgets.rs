use serde::{Deserialize, Serialize};

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Budgets {
    /// One in any other unit is refused.
    #[n(1)]
    pub units: Vec<BudgetUnit>,
}

#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum BudgetUnit {
    #[n(1)]
    Tokens,
    /// Millionths of a US dollar.
    #[n(2)]
    MicroUsd,
    #[n(3)]
    Requests,
    #[serde(other)]
    #[n(4)]
    Unknown,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Budget {
    pub most: u64,
    pub unit: BudgetUnit,
}
