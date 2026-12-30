//! What a client asks before restarting a chat's agent, once the hub has refused to stop what it's doing without
//! being told to.

use crate::calls::count;

const PICKS_UP: &str = "The conversation picks up where it was.";

/// Where the restart was asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Restarting {
    /// The chat's menu.
    TheAgent,
    /// The round arrow of a server the agent doesn't have yet, by the person's name for it.
    ToReload(String),
}

impl Restarting {
    pub fn stops(&self, turn: bool, commands: u32) -> String {
        if commands > 0 && !turn {
            let them = if commands == 1 { "it" } else { "them" };
            let running = count(usize::try_from(commands).unwrap_or(usize::MAX), "command", "commands");
            return format!("It has {running} running in the background, and restarting stops {them}. {PICKS_UP}");
        }
        match self {
            Restarting::TheAgent => format!("It's working, and restarting stops its turn. {PICKS_UP}"),
            Restarting::ToReload(server) => {
                format!("Reloading {server} restarts the agent, which stops its turn. {PICKS_UP}")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_names_the_turn_it_stops_or_else_the_commands_in_the_background() {
        let menu = Restarting::TheAgent;
        let reload = Restarting::ToReload("Brilliant".into());

        assert_eq!(
            menu.stops(true, 2),
            "It's working, and restarting stops its turn. The conversation picks up where it was.",
            "a turn, whatever runs beside it"
        );
        assert_eq!(
            reload.stops(true, 0),
            "Reloading Brilliant restarts the agent, which stops its turn. The conversation picks up where it was."
        );

        let commands = "It has 2 commands running in the background, and restarting stops them. The conversation \
                        picks up where it was.";
        assert_eq!((menu.stops(false, 2), reload.stops(false, 2)), (commands.into(), commands.into()));
        assert_eq!(
            menu.stops(false, 1),
            "It has 1 command running in the background, and restarting stops it. The conversation picks up where it \
             was."
        );
    }
}
