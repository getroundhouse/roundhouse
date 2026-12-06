use std::io::IsTerminal;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context, bail};
use client_core::{ClientError, Connection};
use protocol::client::ErrorCode;
use protocol::pairing::{Device, Pairing};
use qrcode::QrCode;
use qrcode::render::unicode::Dense1x2;

use crate::args::DeviceCmd;
use crate::run::short;

pub(crate) fn device_command(client: &Connection, command: DeviceCmd) -> anyhow::Result<()> {
    match command {
        DeviceCmd::Pair => pair(client),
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
            let device = named_once(&devices, &named)?;
            client.device_revoke(&device.id)?;
            println!("revoked {}. It has to pair again to reconnect", device.name);
            Ok(())
        }
    }
}

fn pair(client: &Connection) -> anyhow::Result<()> {
    let pairing = client.pairing_start()?;
    println!("{}", pairing_said(&pairing, now_ms())?);
    match client.pairing_wait(&pairing.code) {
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

/// The one device `named` names, by its name or the start of its ID.
fn named_once<'a>(devices: &'a [Device], named: &str) -> anyhow::Result<&'a Device> {
    let found: Vec<_> = devices.iter().filter(|d| d.name == named || d.id.as_str().starts_with(named)).collect();
    let [device] = found.as_slice() else { bail!("name exactly one paired device") };
    Ok(device)
}

/// What `device pair` prints before it waits for a device: the QR code, the link it holds, and how long it works.
fn pairing_said(pairing: &Pairing, now_ms: i64) -> anyhow::Result<String> {
    let minutes =
        Duration::from_millis(u64::try_from(pairing.expires_at_ms - now_ms).unwrap_or(0)).as_secs().div_ceil(60);
    Ok(format!(
        "Scan this on a phone, or paste the link into another desktop's hub switcher:\n\n{}\n\nPairing link:\n{}\n\n\
         The code works once, for the next {minutes} minutes. Waiting for a device...",
        qr_code(&pairing.link.to_string())?,
        pairing.link,
    ))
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

#[cfg(test)]
mod tests {
    use protocol::pairing::{PairingCode, PairingLink};

    use super::*;

    fn device(id: &str, name: &str) -> Device {
        Device { id: id.into(), name: name.to_string(), paired_at_ms: 1, last_seen_ms: 1, connections: 0 }
    }

    #[spec_link::spec("hubs.md", "you-pair-a-device-with-your-hub-by-opening-a-link-that-works-once")]
    #[test]
    fn pairing_prints_the_link_with_a_qr_code_of_it_and_how_long_it_works() {
        let link = PairingLink {
            hub_name: "Studio".to_string(),
            hub_key: "ae58ff8833241ac82d6ff7611046ed67b5072d142c588d0063e942d9a75502b6".to_string(),
            relay: Some("https://usw1.relay.getroundhouse.dev/".to_string()),
            direct: Vec::new(),
            code: PairingCode::from("c0de"),
        };
        let pairing = Pairing { link: link.clone(), code: PairingCode::from("c0de"), expires_at_ms: 600_000 };

        let said = pairing_said(&pairing, 0).unwrap();

        assert!(said.contains(&qr_code(&link.to_string()).unwrap()), "{said}");
        assert!(said.contains(&format!("Pairing link:\n{link}\n")), "{said}");
        assert!(said.ends_with("The code works once, for the next 10 minutes. Waiting for a device..."), "{said}");
    }

    #[spec_link::spec("hubs.md", "on-the-hub-s-machine-you-can-list-the-paired-devices-and-revoke-any-of-them")]
    #[test]
    fn a_device_to_revoke_is_named_by_its_name_or_the_start_of_its_id_and_has_to_be_the_only_one() {
        let devices = [device("a1b2c3", "Ada’s iPhone"), device("a1d4e5", "Studio"), device("f6a7b8", "Studio")];

        let by_name = named_once(&devices, "Ada’s iPhone").unwrap();
        let by_id = named_once(&devices, "a1d").unwrap();
        let more_than_one = named_once(&devices, "a1");
        let same_name = named_once(&devices, "Studio");
        let none = named_once(&devices, "Grace’s iPad");

        assert_eq!((by_name.id.as_str(), by_id.id.as_str()), ("a1b2c3", "a1d4e5"));
        assert!(more_than_one.is_err() && same_name.is_err() && none.is_err());
    }
}
