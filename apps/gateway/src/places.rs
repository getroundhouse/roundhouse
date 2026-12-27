use std::collections::HashMap;
use std::net::{IpAddr, Ipv6Addr};
use std::sync::Arc;

use parking_lot::Mutex;

/// How many connections there can be at once. Each has two buffers and an iroh connection, which have to fit in a small
/// machine's memory.
const AT_ONCE: usize = 1024;

/// How many of those one address can have, so it can't take them all. It leaves room for an office behind one address.
pub const EACH_ADDRESS: usize = 64;

/// Who has the places there are for connections.
#[derive(Clone, Default)]
pub(crate) struct Places(Arc<Mutex<Taken>>);

#[derive(Default)]
struct Taken {
    all: usize,
    by: HashMap<IpAddr, usize>,
}

/// One connection's place, which is free again once this is dropped.
pub(crate) struct Place {
    places: Places,
    of: IpAddr,
}

impl Places {
    /// `None` when every place is taken, or `ip` has as many as it can.
    pub(crate) fn take(&self, ip: IpAddr) -> Option<Place> {
        let of = counted_as(ip);
        let mut taken = self.0.lock();
        let has = taken.by.get(&of).copied().unwrap_or_default();
        if taken.all == AT_ONCE || has == EACH_ADDRESS {
            return None;
        }
        taken.all += 1;
        taken.by.insert(of, has + 1);
        Some(Place { places: self.clone(), of })
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let mut taken = self.places.0.lock();
        taken.all -= 1;
        if let Some(has) = taken.by.get_mut(&self.of) {
            *has -= 1;
            if *has == 0 {
                taken.by.remove(&self.of);
            }
        }
    }
}

/// An IPv6 address counts as its /64, since one machine usually has a whole one to choose addresses from.
fn counted_as(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V4(_) => ip,
        IpAddr::V6(v6) => Ipv6Addr::from_bits(v6.to_bits() & !u128::from(u64::MAX)).into(),
    }
}

#[cfg(test)]
mod tests {
    use std::net::Ipv4Addr;

    use super::*;

    #[test]
    fn an_address_gets_a_place_back_once_a_connection_ends() {
        let places = Places::default();
        let ip = "192.0.2.1".parse().unwrap();
        let mut taken: Vec<_> = (0..EACH_ADDRESS).map(|_| places.take(ip).unwrap()).collect();

        assert!(places.take(ip).is_none());
        assert!(
            places.take("192.0.2.2".parse().unwrap()).is_some(),
            "one address's connections leave another's places alone"
        );

        taken.pop();
        assert!(places.take(ip).is_some());

        taken.clear();
        assert!(places.0.lock().by.is_empty(), "an address with no connections isn't remembered");
    }

    #[test]
    fn many_addresses_cant_take_more_places_than_there_are() {
        let places = Places::default();
        let ip = |n: usize| Ipv4Addr::from_bits(u32::try_from(n).unwrap()).into();
        let mut taken: Vec<_> = (0..AT_ONCE).map(|n| places.take(ip(n)).unwrap()).collect();

        assert!(places.take(ip(AT_ONCE)).is_none());

        taken.pop();
        assert!(places.take(ip(AT_ONCE)).is_some());
    }

    #[test]
    fn a_whole_ipv6_64_counts_as_one_address() {
        let places = Places::default();
        let _taken: Vec<_> = (0..EACH_ADDRESS)
            .map(|host| places.take(format!("2001:db8:0:1::{host:x}").parse().unwrap()).unwrap())
            .collect();

        assert!(places.take("2001:db8:0:1:ffff::1".parse().unwrap()).is_none());
        assert!(places.take("2001:db8:0:2::1".parse().unwrap()).is_some());
    }
}
