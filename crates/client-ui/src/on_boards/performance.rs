use std::time::{Duration, Instant};

use client_core::diagnostics::{Completed, IpVersion, Path, Pending};
use gpui_kit::FrameSample;
use look::on_boards::Undecided;

use super::connection::RouteSample;
use crate::performance::card::View;
use crate::performance::history::{COLUMNS, Plot};
use crate::performance::metrics::{Reading, Snapshot};
use crate::performance::popover;
pub use crate::performance::popover::StatsArea;
use crate::performance::usage::Usage;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum StatsTime {
    Live,
    Paused,
}

pub fn performance_stats(area: StatsArea, time: StatsTime) -> Undecided {
    let route = match time {
        StatsTime::Live => RouteSample::Direct,
        StatsTime::Paused => RouteSample::Relayed,
    };
    card(area, route)
}

pub fn connection(route: RouteSample) -> Undecided {
    card(StatsArea::Connection, route)
}

fn card(area: StatsArea, route: RouteSample) -> Undecided {
    Undecided::new(move |window, cx| {
        let paused = (route == RouteSample::Relayed).then_some(SELECTED);
        let path = if paused.is_some() { Path::Relay } else { Path::Direct(IpVersion::V4) };
        let mut plot = example(path);
        let (connection, changes) = route.sample();
        plot.changes = changes;
        let view = View::new(area, plot, paused, cx);
        popover::draw(&view, Some(connection), window, cx)
    })
}

pub(super) const RELAY_HOST: &str = "euc1.relay.getroundhouse.dev";
const SELECTED: usize = 29;
const RTT_MS: [u16; 50] = [
    28, 31, 32, 29, 33, 29, 26, 27, 31, 28, 26, 29, 30, 31, 44, 51, 40, 34, 30, 32, 28, 26, 31, 30, 29, 32, 37, 44, 78,
    108, 87, 65, 56, 41, 39, 34, 29, 32, 30, 28, 28, 32, 34, 42, 38, 32, 31, 28, 30, 32,
];
const DOWN_KB: [u16; 50] = [
    120, 80, 280, 480, 380, 650, 470, 250, 60, 110, 70, 250, 780, 1230, 1640, 710, 410, 520, 180, 80, 0, 0, 110, 180,
    520, 780, 1500, 2350, 3100, 3820, 2800, 1360, 580, 510, 230, 90, 50, 0, 70, 280, 640, 820, 1420, 1150, 780, 450,
    860, 1210, 930, 1420,
];
const UP_KB: [u16; 50] = [
    35, 120, 270, 160, 70, 25, 20, 30, 25, 330, 625, 310, 80, 60, 30, 120, 420, 210, 180, 25, 0, 0, 40, 120, 380, 520,
    420, 120, 240, 310, 170, 80, 45, 25, 170, 375, 185, 25, 40, 150, 360, 150, 85, 40, 30, 40, 90, 210, 95, 38,
];
const REQUEST_MS: [u16; 50] = [
    22, 0, 30, 52, 27, 19, 41, 34, 0, 42, 31, 20, 28, 56, 86, 34, 24, 0, 27, 18, 0, 0, 32, 23, 30, 34, 52, 42, 78, 186,
    112, 68, 42, 30, 29, 34, 0, 0, 21, 28, 35, 45, 0, 52, 28, 0, 43, 35, 18, 23,
];
fn example(path: Path) -> Snapshot {
    let ms = Duration::from_millis;
    let readings = (0..usize::from(COLUMNS))
        .map(|i| {
            let (count, oldest) = if i == SELECTED { (7, 186) } else { (3, 124) };
            Some(Reading {
                path: Some(path),
                rtt: Some(ms(RTT_MS[i].into())),
                down: Some(f32::from(DOWN_KB[i]) * 1000.0),
                up: Some(f32::from(UP_KB[i]) * 1000.0),
                pending: Pending { count, oldest: Some(ms(oldest)) },
                ..Reading::default()
            })
        })
        .collect();
    let requests: Vec<_> = REQUEST_MS
        .into_iter()
        .map(|elapsed| {
            (elapsed > 0).then(|| Completed {
                name: "Open diff",
                end: Instant::now(),
                elapsed: ms(elapsed.into()),
                queued: Some(ms(8)),
                first_byte: Some(ms(112)),
                download: Some(ms(54)),
                decode: Some(ms(12)),
                retry: false,
                timeout: false,
            })
        })
        .collect();
    Snapshot {
        frames: frames(),
        readings,
        changes: Vec::new(),
        variation: Some(ms(6)),
        loss: Some(0.2),
        p95: Some(ms(86)),
        slowest: requests[SELECTED],
        requests,
        count: 42,
        retries: 1,
        timeouts: 0,
    }
}

fn frames() -> Plot {
    let usage = Usage { cpu_percent: Some(23.0), memory_bytes: Some(284 * 1_048_576) };
    let mut frames = Plot::new(&std::collections::VecDeque::new(), None, usage, Duration::ZERO);
    frames.fps = Some(59.0);
    frames.missed_percent = Some(2.4);
    frames.slowest = Some(SELECTED);
    let us = Duration::from_micros;
    frames.peak = us(52_400);
    frames.p99 = us(31_600);
    for (i, column) in frames.columns.iter_mut().enumerate() {
        let interval = match i {
            SELECTED => frames.peak,
            5 | 14 | 28 | 39 | 45 => frames.p99,
            _ => us(16_500),
        };
        column.scroll = matches!(i, 1..=4 | 11..=14 | 26..=34 | 39..=40 | 44..=46);
        column.worst = Some(FrameSample {
            interval: Some(interval),
            draw: us(14_100),
            submit: us(5600),
            main_wait: Some(us(31_900)),
            input: Some(us(50_400)),
            layout: us(5700),
            prepaint: us(5300),
            paint: us(3100),
            invalidations: 12,
            scrolled: column.scroll,
            ..FrameSample::default()
        });
    }
    frames
}
