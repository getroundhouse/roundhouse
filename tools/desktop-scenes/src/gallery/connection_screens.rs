use desktop::app::ConnectionStage;
use protocol::client::startup::StartupFailure;
use protocol::client::updates::{Check, Reading, UpdateAttempt};
use test_hub::TestHub;

use super::frame::Frame;
use super::screens::FOCUS;
use super::steps::{Screen, Step};
use super::update_screens::newer_hub;
use super::worlds::{conversation, hub_update_found, own_hub};

const STUDIO: Step = Step::OnAPairedHub("Studio");
const CHAT: Step = Step::Select(FOCUS);
const RECONNECT: Step = Step::Connecting(ConnectionStage::Connecting, None);
const HIDE: Step = Step::Click("toggle-sidebar");
const UPDATED: Step = Step::HubUpdated(43, None);

const fn window(name: &'static str, hub: Option<fn() -> TestHub>, steps: &'static [Step]) -> Screen {
    Screen { name, hub, frame: Frame::Layout, steps }
}

pub(super) const SCREENS: &[Screen] = &[
    window("hub-starting", None, &[Step::Connecting(ConnectionStage::Starting, Some("1.0.1"))]),
    window("hub-updating-at-first", None, &[Step::HubUpdated(0, Some("1.0.1"))]),
    window("hub-updating", None, &[Step::HubUpdated(43, Some("1.0.1"))]),
    window(
        "hub-updating-hidden",
        Some(conversation),
        &[CHAT, HIDE, UPDATED, Step::Click("compact-hub"), Step::Point("workspace-title")],
    ),
    window("hub-loading", None, &[Step::Connecting(ConnectionStage::Loading, Some("1.0.1"))]),
    window("hub-connecting", None, &[Step::Connecting(ConnectionStage::Connecting, Some("1.0.1"))]),
    window("studio-connecting", None, &[STUDIO, Step::Connecting(ConnectionStage::Connecting, Some("1.0.1"))]),
    window("studio-unreachable", None, &[Step::Offline]),
    window("restart-preparing", Some(conversation), &[CHAT, Step::UpdateReady("1.0.1"), Step::PreparingRestart]),
    window(
        "app-older-preparing",
        None,
        &[Step::AcrossABreak(newer_hub), Step::UpdateReady("1.1.0"), Step::PreparingRestart],
    ),
    window("studio-offer", Some(hub_update_found), &[CHAT, STUDIO, Step::WaitFor("update-hub")]),
    window("studio-updating", Some(updating), &[CHAT, STUDIO, Step::WaitFor("update-card")]),
    window("studio-restarting", Some(updating), &[CHAT, STUDIO, Step::WaitFor("update-card"), RECONNECT]),
    window("studio-restarting-hidden", Some(updating), &[CHAT, STUDIO, Step::WaitFor("update-card"), HIDE, RECONNECT]),
    window(
        "studio-restarted-at-first",
        Some(updating),
        &[CHAT, STUDIO, Step::WaitFor("update-card"), Step::HubUpdated(0, None)],
    ),
    window("studio-restarted", Some(updating), &[CHAT, STUDIO, Step::WaitFor("update-card"), UPDATED]),
    window("studio-reconnecting", Some(conversation), &[CHAT, STUDIO, RECONNECT]),
    window("studio-reconnecting-hidden", Some(conversation), &[CHAT, STUDIO, HIDE, RECONNECT]),
    window("hub-disk-full", None, &[Step::HubDidntStart(|| StartupFailure::DiskFull)]),
    window("hub-too-old", None, &[Step::HubDidntStart(|| StartupFailure::TooOld { release: "1.0".to_owned() })]),
    window("studio-offline", Some(conversation), &[CHAT, Step::Offline]),
    window("studio-current", Some(conversation), &[CHAT, STUDIO]),
];

fn updating() -> TestHub {
    let hub = own_hub();
    hub.set_hub_update(
        Check::Checked(Reading { at_ms: test_hub::NOW_MS, version: None }),
        Some(UpdateAttempt::UnderWay { to: test_hub::BUILD.to_string() }),
    );
    hub
}
