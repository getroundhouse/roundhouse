//! The phone commands: pairing a phone with the hub, and choosing which clients can reach it, which the hub's list of clients says.

use std::io::IsTerminal;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context, bail};
use client_core::{ClientError, Connection};
use protocol::client::ErrorCode;
use qrcode::QrCode;
use qrcode::render::unicode::Dense1x2;

use crate::args::PhoneCmd;
use crate::run::short;

pub(crate) fn phone_command(client: &Connection, command: PhoneCmd) -> anyhow::Result<()> {
    match command {
        PhoneCmd::Pair => pair(client),
        PhoneCmd::List => {
            let devices = client.device_list()?;
            if devices.is_empty() {
                println!("no clients are listed. Pair a device with `roundhouse phone pair`");
            }
            for device in devices {
                // A client the hub's machine listed itself has no times: the list keeps none, and only pairing notes them.
                let seen = match (device.connections, device.last_seen_ms) {
                    (1.., _) => "connected".to_string(),
                    (0, 0) => "not connected".to_string(),
                    (0, at_ms) => format!("last seen {}", ago(at_ms)),
                };
                let paired = if device.paired_at_ms > 0 {
                    format!("  paired {}", ago(device.paired_at_ms))
                } else {
                    String::new()
                };
                println!("{}  {}{paired}  {seen}", short(device.id.as_str()), device.name);
            }
            Ok(())
        }
        PhoneCmd::Revoke { phone } => {
            let devices = client.device_list()?;
            let found: Vec<_> =
                devices.iter().filter(|d| d.name == phone || d.id.as_str().starts_with(&phone)).collect();
            let [device] = found.as_slice() else { bail!("name exactly one listed client") };
            client.device_revoke(&device.id)?;
            println!("revoked {}. It has to pair again, or list itself, to reconnect", device.name);
            Ok(())
        }
    }
}

fn pair(client: &Connection) -> anyhow::Result<()> {
    let pairing = client.pairing_start()?;
    println!("Scan this on your phone, or paste the link into another desktop's hub switcher:\n");
    println!("{}\n", qr_code(&pairing.link.to_string())?);
    println!("Pairing link:\n{}\n", pairing.link);
    let minutes =
        Duration::from_millis(u64::try_from(pairing.expires_at_ms - now_ms()).unwrap_or(0)).as_secs().div_ceil(60);
    println!("The code works once, for the next {minutes} minutes. Waiting for a device...");
    match client.pairing_wait(&pairing.code) {
        Ok(device) => {
            println!("Paired with {}", device.name);
            Ok(())
        }
        Err(ClientError::Api(e)) if e.code == ErrorCode::NotFound => bail!(
            "the code expired before a device paired. The device has to be on the same network or tailnet as this machine, and a firewall has to let roundhoused accept connections. Run `roundhouse phone pair` for a new code"
        ),
        Err(e) => Err(e).context("waiting for a phone to pair"),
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
