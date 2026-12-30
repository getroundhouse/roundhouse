//! Hubs whose provider starts `test-worker`'s stand-ins, which dial in and are admitted as a real worker is.

mod chats;
mod provider;
mod turns;

pub(super) use chats::{
    TIMEOUT, a_chat, a_turn, cache_held, create_chat, first_prompt, first_reply, logged_in, logged_in_as, sends,
    the_agent_reports, the_agent_says, titling, workspace_reply,
};
pub(super) use provider::{
    Asked, hub_keeping_base_images, hub_set_up_with_stand_in_workers, hub_with_environment, hub_with_stand_in_workers,
    hub_with_stand_in_workers_reading,
};
