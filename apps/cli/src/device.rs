use std::io::IsTerminal;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context, bail};
use client_core::{ClientError, Connection};
use protocol::client::ErrorCode;
use protocol::pairing::Device;
use qrcode::QrCode;
use qrcode::render::unicode::Dense1x2;
use tokio::runtime::Handle;

use crate::args::DeviceCmd;

pub(crate) fn device_command(runtime: &Handle, client: &Connection, command: DeviceCmd) -> anyhow::Result<()> {
    match command {
        DeviceCmd::Pair => pair(runtime, client),
        DeviceCmd::List => {
            let devices = client.device_list()?;
            if devices.is_empty() {
                println!("no device has paired. Pair a device with `roundhouse device pair`");
            }
            for device in devices {
                let seen = if device.connections > 0 {
                    "connected".to_string()
                } else {
                    format!("last seen {}", ago(device.last_seen_ms))
                };
                let paired = ago(device.paired_at_ms);
                println!("{}  {}  paired {paired}  {seen}", short(device.id.as_str()), device.name);
            }
            Ok(())
        }
        DeviceCmd::Revoke { device: named } => {
            let devices = client.device_list()?;
            let Some(device) = selected(&devices, &named) else { bail!("name exactly one paired device") };
            client.device_revoke(&device.id)?;
            println!("revoked {}. It has to pair again to reconnect", device.name);
            Ok(())
        }
    }
}

fn selected<'a>(devices: &'a [Device], named: &str) -> Option<&'a Device> {
    let mut matches = devices.iter().filter(|d| d.name == named || d.id.as_str().starts_with(named));
    let device = matches.next()?;
    matches.next().is_none().then_some(device)
}

fn pair(runtime: &Handle, client: &Connection) -> anyhow::Result<()> {
    let pairing = client.pairing_start()?;
    println!("Scan this on a phone, or paste the link into another desktop's hub switcher:\n");
    println!("{}\n", qr_code(&pairing.link.to_string())?);
    println!("Pairing link:\n{}\n", pairing.link);
    let minutes =
        Duration::from_millis(u64::try_from(pairing.expires_at_ms - now_ms()).unwrap_or(0)).as_secs().div_ceil(60);
    println!("The code works once, for the next {minutes} minutes. Waiting for a device...");
    match client_dial::block_on(runtime, client.pairing_wait(&pairing))? {
        Ok(device) => {
            println!("Paired with {}", device.name);
            Ok(())
        }
        Err(ClientError::Api(e)) if e.code == ErrorCode::NotFound => bail!(
            "the code expired before a device paired. Both machines need the internet, to reach a relay. Run `roundhouse device pair` for a new code"
        ),
        Err(e) => Err(e).context("waiting for a device to pair"),
    }
}

/// Light on dark, with the colors set when printing to a terminal, so a camera reads it whatever the terminal's
/// theme.
fn qr_code(link: &str) -> anyhow::Result<String> {
    let code = QrCode::new(link.as_bytes()).context("making a QR code")?;
    let image =
        code.render::<Dense1x2>().dark_color(Dense1x2::Light).light_color(Dense1x2::Dark).quiet_zone(true).build();
    if !std::io::stdout().is_terminal() {
        return Ok(image);
    }
    Ok(image.lines().map(|line| format!("\x1b[97;40m{line}\x1b[0m")).collect::<Vec<_>>().join("\n"))
}

fn short(id: &str) -> &str {
    &id[..id.len().min(8)]
}

fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

fn ago(at_ms: i64) -> String {
    let seconds = (now_ms() - at_ms).max(0) / 1000;
    match seconds {
        0..60 => "just now".to_string(),
        60..3600 => format!("{} min ago", seconds / 60),
        3600..86_400 => format!("{} h ago", seconds / 3600),
        _ => format!("{} days ago", seconds / 86_400),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_or_key_prefix_must_match_exactly_one_device() {
        let device = |id: &str, name: &str| Device {
            id: id.into(),
            name: name.into(),
            paired_at_ms: 0,
            last_seen_ms: 0,
            connections: 0,
        };
        let devices = [device("abcd", "abc"), device("abef", "Phone"), device("1234", "Phone"), device("5678", "123")];

        assert_eq!(selected(&devices, "abc"), Some(&devices[0]));
        assert_eq!(selected(&devices, "abe"), Some(&devices[1]));
        for ambiguous_or_missing in ["Phone", "ab", "123", "Pho", "phone", "missing"] {
            assert_eq!(selected(&devices, ambiguous_or_missing), None);
        }
    }
}
