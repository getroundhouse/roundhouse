//! Service identities used by the client exporters.
//! The hub authenticates the device separately, using the connection.

#[derive(Clone, Copy)]
pub struct Service(&'static str);

impl Service {
    pub const DESKTOP: Self = Self("roundhouse-desktop");
    pub const IOS: Self = Self("roundhouse-ios");

    pub const fn name(self) -> &'static str {
        self.0
    }
}
