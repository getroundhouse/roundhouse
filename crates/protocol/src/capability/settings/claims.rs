use super::{Budgets, LiveChanges};
use crate::capability::Claimed;
use crate::capability::area::area;

area! { "a chat's settings";
    /// A model can be chosen from the agent's catalog, or named by its full ID, which the agent says whether it knows.
    Models => 1 models: Claimed,
    /// A running agent can report a replacement catalog, and answer
    /// [`Control::ListModels`](crate::capability::Control::ListModels).
    DiscoveredModels => 2 discovered_models: Claimed,
    /// How hard the model thinks can be chosen, from the efforts each model offers.
    Effort => 3 effort: Claimed,
    /// How fast the model answers can be chosen, from the speeds each model offers. The agent reports the speed it runs
    /// at whenever that isn't the one chosen, and again once it is, and the hub keeps it on the session's record.
    Speed => 4 speed: Claimed,
    /// A persona, the agent's set of instructions, tools and rules, can be chosen from those the agent lists.
    Personas => 5 personas: Claimed,
    /// A style for the agent's replies can be chosen, from those the agent lists whole whenever they change.
    Styles => 6 styles: Claimed,
    /// How much the agent's replies say can be chosen, from little to a lot.
    Verbosity => 7 verbosity: Claimed,
    /// A chat can be given a budget, and the agent ends the turn as over budget once it's spent.
    Budgets => 8 budgets: Budgets,
    /// A stronger model can be chosen for the agent to ask for advice, and each time it asks is one more call.
    Advisor => 9 advisor: Claimed,
    /// A change of a setting [`LiveChanges`] has reaches a running agent, which agrees before the hub saves it, and
    /// takes it when [`Takes`](super::Takes) says. A change of any other waits for the next launch.
    LiveChanges => 10 live_changes: LiveChanges,
}
