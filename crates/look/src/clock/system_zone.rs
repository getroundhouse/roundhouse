//! The time zone the device is set to.

#[cfg(all(test, any(target_os = "macos", target_os = "ios")))]
pub(super) use system::rules;
pub(super) use system::system_zone;

#[cfg(any(target_os = "macos", target_os = "ios"))]
mod system {
    use jiff::tz::TimeZone;
    use objc2_foundation::NSTimeZone;
    use parking_lot::Mutex;

    /// As Foundation has it. jiff reads the zone from `/etc/localtime` and its rules from `/usr/share/zoneinfo`, and
    /// reads every time as UTC without them, as times on an iPhone were. The Mac takes it from Foundation too, so its
    /// tests run the iPhone's way. Read again only when the zone's name changes, as it does when the device moves to
    /// another zone. From jiff's zone files where Foundation's rules can't be read, and from jiff's own reading of the
    /// system where neither can.
    pub(in super::super) fn system_zone() -> TimeZone {
        static READ: Mutex<Option<(String, TimeZone)>> = Mutex::new(None);

        let set = NSTimeZone::localTimeZone();
        let name = set.name().to_string();
        let mut read = READ.lock();
        if let Some((read_name, zone)) = read.as_ref()
            && *read_name == name
        {
            return zone.clone();
        }
        let zone = rules(&set).or_else(|| TimeZone::get(&name).ok()).unwrap_or_else(TimeZone::system);
        *read = Some((name, zone.clone()));
        zone
    }

    /// From the rules Foundation keeps for `zone`, in the form of the zone files jiff reads. `None` where they aren't.
    pub(in super::super) fn rules(zone: &NSTimeZone) -> Option<TimeZone> {
        TimeZone::tzif(&zone.name().to_string(), &zone.data().to_vec()).ok()
    }
}

#[cfg(not(any(target_os = "macos", target_os = "ios")))]
mod system {
    use jiff::tz::TimeZone;

    /// As jiff reads it from the system.
    pub(in super::super) fn system_zone() -> TimeZone {
        TimeZone::system()
    }
}
