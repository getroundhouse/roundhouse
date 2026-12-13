use crate::Station;

// Creation order. The second visit to Sants adds distance but shares the first visit's pin.
const VISITS: [&str; 8] = ["shinjuku", "redfern", "egmore", "sants", "finse", "bonaventure", "retiro", "sants-2"];
pub(super) const LAST: usize = VISITS.len() - 1;
pub(super) type Location = (f32, f32);

#[expect(clippy::expect_used, reason = "each example is a name from the station catalogue")]
fn named(name: &str) -> Station {
    Station::for_workspace(name).expect("station from the project fixture")
}

pub(super) fn station(index: usize) -> Station {
    named(VISITS[index])
}

pub(super) fn location(index: usize) -> Location {
    let place = station(index);
    (place.latitude, place.longitude)
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Sample {
    Short,
    Project,
    All,
}

impl Sample {
    pub(super) fn visits(self) -> Vec<Station> {
        if self == Self::Short {
            return VISITS.iter().map(|key| named(key)).collect();
        }
        history(self == Self::All)
    }

    pub(super) fn counts(self) -> String {
        let places: Vec<_> = pins(self).collect();
        let countries: std::collections::HashSet<_> = places.iter().map(|place| place.code).collect();
        format!("{} stations   ·   {} countries", places.len(), countries.len())
    }
}

// A project uses every name before it starts using numbered names. Interleave a second project's visits.
fn history(across: bool) -> Vec<Station> {
    let places: Vec<_> = include_str!("../../stations/stations.tsv")
        .lines()
        .filter_map(|line| line.split_once('\t'))
        .map(|(key, _)| named(key))
        .collect();
    let mut visits = Vec::new();
    for index in 0..250 {
        if across && index % 5 == 0 {
            visits.push(places[(index * 3 + 10) % places.len()]);
        }
        let stride = if index < places.len() { 71 } else { 47 };
        visits.push(places[(index * stride + 9) % places.len()]);
    }
    visits
}

pub(super) fn pins(sample: Sample) -> impl Iterator<Item = Station> {
    let mut seen = std::collections::HashSet::new();
    sample.visits().into_iter().filter(move |s| seen.insert(s.title()))
}

fn angle(a: Station, b: Station) -> f64 {
    let lat_a = f64::from(a.latitude).to_radians();
    let lat_b = f64::from(b.latitude).to_radians();
    let span = (f64::from(b.longitude) - f64::from(a.longitude)).to_radians();
    let half = |radians: f64| (radians * 0.5).sin().powi(2);
    let haversine = half(lat_b - lat_a) + lat_a.cos() * lat_b.cos() * half(span);
    2.0 * haversine.sqrt().min(1.0).asin()
}

pub(super) struct Distance {
    pub km: String,
    pub laps: String,
    pub count: usize,
}

pub(super) fn distance(sample: Sample) -> Distance {
    let visits = sample.visits();
    let radians: f64 = visits.array_windows().map(|[a, b]| angle(*a, *b)).sum();
    let mut km = format!("{:.0}", radians * 6_371.008_8);
    for i in (1..km.len()).rev().skip(2).step_by(3) {
        km.insert(i, ',');
    }
    let laps = format!("{:.1}", radians / std::f64::consts::TAU);
    Distance { km: format!("{km} km"), laps, count: visits.len() }
}
