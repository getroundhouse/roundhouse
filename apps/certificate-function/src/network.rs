use std::fmt;
use std::net::{IpAddr, Ipv6Addr};

/// How many hubs can get their first address from one network in a day. Let's Encrypt gives 50 new certificates a week
/// for the whole domain, so this keeps one person's script from using them up in a day.
pub const NEW_HUBS_A_DAY: u32 = 5;

/// An IPv4 address, or the first 48 bits of an IPv6 one, which is the most a site is usually given.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Network(IpAddr);

impl Network {
    pub fn of(address: IpAddr) -> Self {
        Self(match address.to_canonical() {
            IpAddr::V4(address) => address.into(),
            IpAddr::V6(address) => Ipv6Addr::from_bits(address.to_bits() & !(u128::MAX >> 48)).into(),
        })
    }
}

impl fmt::Display for Network {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// Days since 1970, in UTC.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Day(pub u64);

impl Day {
    pub fn at(now_ms: u64) -> Self {
        Self(now_ms / (24 * 60 * 60 * 1000))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_one_site_has_are_one_network() {
        let network = |address: &str| Network::of(address.parse().unwrap());

        assert_eq!(network("2001:db8:1:2::3"), network("2001:db8:1:ffff::4"));
        assert_ne!(network("2001:db8:1::1"), network("2001:db8:2::1"));
        assert_eq!(network("::ffff:192.0.2.1"), network("192.0.2.1"));
        assert_ne!(network("192.0.2.1"), network("192.0.2.2"));
    }
}
