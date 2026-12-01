#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InputDevice {
    /// `None` if the system doesn't say.
    pub name: Option<String>,
    pub sample_rate: u32,
    pub channels: u16,
}
