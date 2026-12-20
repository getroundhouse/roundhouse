//! The provider here puts a stand-in for each workspace's worker in the hub's map as it's asked for the instance, so
//! the hub never asks it to start a worker.

mod chats;
mod provider;

pub(super) use chats::{
    TIMEOUT, a_chat, a_turn, answering_first, answering_first_in_time, cache_held, logged_in, logged_in_as, opened,
    the_agent_reports, the_agent_says, titling,
};
pub(super) use provider::{
    Asked, hub_keeping_base_images, hub_whose_stand_ins_answer_first, hub_with_environment, hub_with_stand_in_workers,
    hub_with_stand_in_workers_reading,
};
