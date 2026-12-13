use std::sync::LazyLock;

/// Each row in stations.tsv gives the hub's name, the name and place to show, the map's two-letter
/// country code, the country, latitude and longitude in degrees, the English Wikipedia article
/// and a fact written for the card. Additional sources are in tools/stations/sources.tsv.
/// Only the link in the card needs a network.
#[derive(Clone, Copy, Debug)]
pub struct Station {
    key: &'static str,
    pub(super) title: &'static str,
    pub(crate) place: &'static str,
    pub(crate) code: &'static str,
    pub(super) country: &'static str,
    pub(crate) latitude: f32,
    pub(crate) longitude: f32,
    pub(super) article: &'static str,
    pub(crate) story: &'static str,
}

#[expect(clippy::expect_used, reason = "the bundled catalogue is checked in full by the station tests")]
static STATIONS: LazyLock<Vec<Station>> = LazyLock::new(|| {
    include_str!("stations.tsv").lines().map(|row| Station::from_row(row).expect("a station in stations.tsv")).collect()
});

impl Station {
    /// The hub appends -2, -3 and so on when a name is taken. A title or branch can change independently.
    pub fn for_workspace(name: &str) -> Option<Self> {
        let key = match name.split_once('-') {
            Some((key, digits))
                if !digits.starts_with('0')
                    && digits.bytes().all(|b| b.is_ascii_digit())
                    && digits.parse::<u32>().is_ok_and(|n| n >= 2) =>
            {
                key
            }
            _ => name,
        };
        STATIONS.binary_search_by_key(&key, |station| station.key).ok().map(|at| STATIONS[at])
    }

    fn from_row(row: &'static str) -> Option<Self> {
        let mut fields = row.split('\t');
        let station = Self {
            key: fields.next()?,
            title: fields.next()?,
            place: fields.next()?,
            code: fields.next()?,
            country: fields.next()?,
            latitude: fields.next()?.parse().ok()?,
            longitude: fields.next()?.parse().ok()?,
            article: fields.next()?,
            story: fields.next()?,
        };
        if station.code.len() != 2 || !station.code.bytes().all(|letter| letter.is_ascii_uppercase()) {
            return None;
        }
        fields.next().is_none().then_some(station)
    }

    pub fn title(self) -> &'static str {
        self.title
    }

    pub fn url(self) -> String {
        format!("https://en.wikipedia.org/wiki/{}", self.article)
    }

    pub(crate) fn flag(self) -> String {
        // The two regional indicators follow the same order as the letters A to Z.
        self.code.bytes().filter_map(|letter| char::from_u32(0x1f1e6 + u32::from(letter - b'A'))).collect()
    }

    pub(crate) fn coordinates(self) -> (String, String) {
        let (lat, lon) = (self.latitude, self.longitude);
        let north = if lat < 0.0 { 'S' } else { 'N' };
        let east = if lon < 0.0 { 'W' } else { 'E' };
        (format!("{:.2}° {north}", lat.abs()), format!("{:.2}° {east}", lon.abs()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbered_workspaces_keep_their_station() {
        for name in ["sants", "sants-2", "sants-421"] {
            let station = Station::for_workspace(name).unwrap();
            assert_eq!(station.title(), "Barcelona Sants");
            assert_eq!(station.url(), "https://en.wikipedia.org/wiki/Barcelona_Sants_railway_station");
        }
        for name in ["", "login", "sants-", "sants-1", "sants-02", "sants-2-3", "sants-+2", "sants/start"] {
            assert!(Station::for_workspace(name).is_none(), "{name}");
        }
    }

    #[test]
    fn flags_use_the_country_code_even_for_numbered_workspaces() {
        assert_eq!(Station::for_workspace("sants-4").unwrap().flag(), "🇪🇸");
        assert_eq!(Station::for_workspace("retiro").unwrap().flag(), "🇦🇷");
        assert_eq!(Station::for_workspace("euston").unwrap().flag(), "🇬🇧");
    }

    #[test]
    fn every_pin_has_dots_in_its_country_to_light_up() {
        for station in STATIONS.iter() {
            let mut found = false;
            let pin = (station.latitude, station.longitude);
            super::super::map::land(pin, (0.5, 0.5), |_, code| found |= code == station.code.as_bytes());
            assert!(found, "{}", station.key);
        }
    }

    #[test]
    fn each_entry_names_a_place_and_an_article() {
        assert!(STATIONS.windows(2).all(|pair| pair[0].key < pair[1].key));
        for station in STATIONS.iter() {
            assert!(!station.article.is_empty() && !station.article.contains([' ', '?', '#']));
            assert!(!station.place.is_empty() && !station.title.is_empty() && !station.story.is_empty());
            assert!((-90.0..=90.0).contains(&station.latitude));
            assert!((-180.0..=180.0).contains(&station.longitude));
        }
    }

    #[test]
    fn the_map_labels_latitude_then_longitude_in_degrees_with_their_hemispheres() {
        for (name, latitude, longitude) in [
            ("sants-4", "41.38° N", "2.14° E"),
            ("retiro", "34.59° S", "58.37° W"),
            ("embarcadero", "37.79° N", "122.40° W"),
        ] {
            let station = Station::for_workspace(name).unwrap();
            assert_eq!(station.coordinates(), (latitude.to_string(), longitude.to_string()), "{name}");
        }
    }
}
