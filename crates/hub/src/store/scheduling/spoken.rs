//! Conversation mode: which device hears and speaks for a chat, and how each reply ended for the person. A reply still
//! to be read out is settled in the commit that takes the conversation from the device that would have read it.

use std::future::pending;

use hub_scheduling::Refusal;
use protocol::event::EventBody;
use protocol::model::{ChatId, ClientDevice, DeviceId, Ending, Interaction, MessageId, SettledBy, SpokenThrough};
use rusqlite::{Connection, params};
use tokio::sync::watch;

use super::super::events::insert_scheduled;
use super::super::replies_heard::{keep_reply_heard_on, replies_unheard_on};
use super::super::{Fact, OneValue, Store, StoreError};
use super::{Commit, Schedule};
use crate::scheduling::SavedSchedule;

/// The reply a device is reading out, which only the chat's task knows.
pub(crate) struct Reading {
    pub(crate) through: SpokenThrough,
    device: DeviceId,
    /// Of the connection it's read on.
    closed: watch::Receiver<bool>,
}

impl Reading {
    /// Whether the device still has the conversation. Once it hasn't, the commit that took it settled the reply.
    pub(super) fn goes_on(&self, interaction: &Interaction) -> bool {
        interaction.device().is_some_and(|has_it| has_it.id == self.device)
    }
}

impl Schedule {
    /// How far the reply being read out has got.
    pub(crate) fn read_through(&self) -> Option<&SpokenThrough> {
        self.reading.as_ref().map(|reading| &reading.through)
    }

    /// Resolves once the connection a reply is read out on has closed. Dropping it loses nothing.
    pub(crate) async fn reading_closed(&mut self) {
        let Some(reading) = &mut self.reading else { return pending().await };
        // One that went without saying so has closed as well.
        let _ = reading.closed.wait_for(|closed| *closed).await;
    }
}

impl Store {
    /// Turns the mode on, which records the rule across the chat, or moves the conversation to `device`, which records
    /// nothing in the log.
    pub(crate) fn start_conversation(&self, chat: &mut Schedule, device: &ClientDevice) -> Result<(), StoreError> {
        chat.change(self, |tx, chat, now, saved| {
            let on = saved.interaction.device().map(|on| on.id == device.id);
            if on == Some(true) {
                return Ok(());
            }
            if on.is_none() && is_closed(tx, chat)? {
                return Err(StoreError::Refused(Refusal::ChatClosed));
            }
            change(tx, chat, saved, Interaction::Conversation { device: Box::new(device.clone()) })?;
            if on.is_none() {
                // After the change, so the rule is the first event recorded under the mode.
                insert_scheduled(
                    tx,
                    chat,
                    now,
                    None,
                    &EventBody::ConversationStarted { device: device.clone() },
                    None,
                )?;
            }
            Ok(())
        })
    }

    pub(crate) fn end_conversation(&self, chat: &mut Schedule) -> Result<(), StoreError> {
        chat.change(self, |tx, chat, _, saved| typed(tx, chat, saved))
    }

    /// `device` has read a reply out this far. If the connection closes before the device says how the reply ended, it
    /// stopped there.
    ///
    /// A device's requests can land out of order, so an earlier place in the same reply changes nothing, and neither
    /// does a place in a reply whose ending the device has said. It can go on with one the hub settled.
    pub(crate) fn read_out(
        &self,
        chat: &mut Schedule,
        device: Option<&ClientDevice>,
        through: SpokenThrough,
        closed: watch::Receiver<bool>,
    ) -> Result<(), StoreError> {
        let device = chat
            .read(self)?
            .in_conversation_on(device.map(|device| &device.id))
            .map_err(StoreError::Refused)?
            .id
            .clone();
        let further = match &chat.reading {
            Some(reading) if reading.through.message == through.message => reading.through.through < through.through,
            _ => self.reply_heard(&chat.id, &through.message)?.is_none_or(|heard| !heard.settled_by.is_device()),
        };
        if further {
            chat.reading = Some(Reading { through, device, closed });
        }
        Ok(())
    }

    /// As the device that read it out says.
    pub(crate) fn reply_ended(
        &self,
        chat: &mut Schedule,
        device: Option<&ClientDevice>,
        message: &MessageId,
        ending: Ending,
    ) -> Result<(), StoreError> {
        chat.change(self, |tx, chat, _, saved| {
            saved.in_conversation_on(device.map(|device| &device.id)).map_err(StoreError::Refused)?;
            keep(tx, chat, message, ending, SettledBy::Device)
        })?;
        chat.reading.take_if(|reading| reading.through.message == *message);
        Ok(())
    }

    /// The device can put it right on another connection. If this fails, leaving the mode settles the reply.
    pub(crate) fn settle_closed_reading(&self, chat: &mut Schedule) -> Result<(), StoreError> {
        let Some(Reading { through: SpokenThrough { message, through }, .. }) = chat.reading.take() else {
            return Ok(());
        };
        chat.change(self, |tx, chat, _, _| keep(tx, chat, &message, Ending::Stopped { through }, SettledBy::Hub))
    }
}

/// Turns the mode off, as anything the person types does.
pub(super) fn typed(tx: &Commit<'_>, chat: &ChatId, saved: &mut SavedSchedule) -> Result<(), StoreError> {
    if saved.interaction.is_typing() { Ok(()) } else { change(tx, chat, saved, Interaction::Typing) }
}

pub(super) fn change(
    tx: &Commit<'_>,
    chat: &ChatId,
    saved: &mut SavedSchedule,
    to: Interaction,
) -> Result<(), StoreError> {
    let device = to.device().map(serde_json::to_string).transpose()?;
    tx.execute("UPDATE chats SET conversation = ? WHERE id = ?", params![device, chat.as_str()])?;
    tx.changed(Fact::Conversation);
    let had = std::mem::replace(&mut saved.interaction, to);
    if had.device().is_none() {
        return Ok(());
    }
    if let Some(SpokenThrough { message, through }) = tx.reading() {
        keep(tx, chat, message, Ending::Stopped { through: *through }, SettledBy::Hub)?;
    }
    for message in replies_unheard_on(tx, chat)? {
        keep(tx, chat, &message, Ending::NotReadOut, SettledBy::Hub)?;
    }
    Ok(())
}

fn keep(tx: &Commit<'_>, chat: &ChatId, message: &MessageId, ending: Ending, by: SettledBy) -> Result<(), StoreError> {
    if keep_reply_heard_on(tx, chat, message, ending, by)?.is_some() {
        tx.changed(Fact::Heard);
    }
    Ok(())
}

/// Asked of the record, since a workspace's archive hides whether its chat is closed from [`SavedSchedule::hold`].
fn is_closed(conn: &Connection, chat: &ChatId) -> Result<bool, StoreError> {
    let query = "SELECT closed_at_ms IS NOT NULL FROM chats WHERE id = ?";
    Ok(conn.query_row(query, [chat.as_str()], OneValue::read)?)
}
