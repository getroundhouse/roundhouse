use libghostty_vt::Terminal;
use libghostty_vt::effect::{
    ConformanceLevel, DeviceAttributeFeature, DeviceAttributes, DeviceType, OnDeviceAttributes, OnPtyWrite,
    PrimaryDeviceAttributes, SecondaryDeviceAttributes, TertiaryDeviceAttributes,
};
use protocol::terminal::TerminalSize;

use super::compressing::Compressing;

/// Lines kept above the screen, as most terminals keep by default.
pub(super) const HISTORY_LINES: usize = 10_000;
/// Room for [`HISTORY_LINES`] at the widths people use, where Ghostty's own limit of about 400 KiB keeps about a
/// thousand at 80 columns. The worker's copy holds the only history.
pub(super) const HISTORY_BYTES: usize = 32 * 1024 * 1024;
/// What most terminals say they are when a program asks.
const ATTRIBUTES: DeviceAttributes = DeviceAttributes {
    primary: PrimaryDeviceAttributes::new(ConformanceLevel::VT220, &[DeviceAttributeFeature::ANSI_COLOR]),
    secondary: SecondaryDeviceAttributes { device_type: DeviceType::VT220, firmware_version: 0, rom_cartridge: 0 },
    tertiary: TertiaryDeviceAttributes { unit_id: 0 },
};

#[derive(Debug, thiserror::Error)]
pub enum MirrorError {
    #[error(transparent)]
    Terminal(#[from] libghostty_vt::Error),
    /// None that Ghostty holds fails.
    #[error("couldn't write a row: {0}")]
    Row(#[from] serde_json::Error),
}

/// A mirror isn't `Send`, since Ghostty's terminal isn't, so it lives on the thread that reads its terminal's output.
#[derive(Debug)]
pub struct Mirror {
    pub(super) terminal: Terminal<'static>,
    pub(super) typing: Option<super::typing::Typing>,
    pub(super) compressing: Compressing,
    pub(super) rows: Option<super::rows::Counting>,
    pub(super) picturing: Option<super::rows::Picturing>,
}

impl Mirror {
    /// Answers nothing the program asks, as a test's copy doesn't.
    pub fn new(size: TerminalSize) -> Result<Self, MirrorError> {
        let mut terminal = Terminal::new(size.cols, size.rows)?;
        terminal.set_scrollback_max_lines(Some(HISTORY_LINES))?.set_scrollback_max_bytes(Some(HISTORY_BYTES))?;
        // A picture is rows of cells, with no images, so a program that asks whether it can show images is told
        // nothing, and shows text instead.
        terminal.set_kitty_image_storage_limit(0)?;
        let compressing = Compressing::default();
        Ok(Self { terminal, typing: None, compressing, rows: None, picturing: None })
    }

    /// Gives `answer` what the program reads back when it asks something of its terminal, such as where the cursor is.
    /// Only the worker's copy answers, so each question is answered once, whether several clients watch or none.
    pub fn answering(size: TerminalSize, answer: impl FnMut(&[u8]) + 'static) -> Result<Self, MirrorError> {
        let mut mirror = Self::new(size)?;
        // Leave clipboard effects unregistered so programs can't read or replace a client's clipboard.
        mirror.terminal.register_effects(Answers(answer))?.with_on_pty_write()?.with_on_device_attributes()?;
        Ok(mirror)
    }

    /// However the output was split up, such as partway through a sequence.
    pub fn write(&mut self, output: &[u8]) {
        self.terminal.vt_write(output);
        if let Some(counting) = &mut self.rows
            && counting.written(&mut self.terminal).is_err()
        {
            // Ghostty fails only when it can't allocate.
            counting.lost();
        }
    }

    pub fn resize(&mut self, size: TerminalSize) -> Result<(), MirrorError> {
        if self.size()? == size {
            return Ok(());
        }
        // Nothing here knows how big a cell is, so a program that asks the size in pixels is told nothing.
        let resized = self.terminal.resize(size.cols, size.rows, 0, 0).map_err(MirrorError::from);
        let Some(counting) = &mut self.rows else { return resized };
        let counted = resized.and_then(|()| counting.resized(&mut self.terminal));
        if counted.is_err() {
            counting.lost();
        }
        counted
    }

    pub(in crate::mirror) fn size(&self) -> Result<TerminalSize, MirrorError> {
        Ok(TerminalSize { cols: self.terminal.cols()?, rows: self.terminal.rows()? })
    }
}

struct Answers<F>(F);

impl<F: FnMut(&[u8]) + 'static> OnPtyWrite for Answers<F> {
    fn on_pty_write(&mut self, _: &Terminal<'_>, bytes: &[u8]) {
        (self.0)(bytes);
    }
}

impl<F: 'static> OnDeviceAttributes for Answers<F> {
    fn on_device_attributes(&mut self, _: &Terminal<'_>) -> Option<DeviceAttributes> {
        Some(ATTRIBUTES)
    }
}
