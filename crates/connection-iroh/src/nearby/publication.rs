use std::io;
use std::num::NonZeroU16;
use std::time::Duration;

use tokio::sync::watch;

use super::DiscoveryKey;
use super::backend::advertise;

const ROTATE_AFTER: Duration = Duration::from_secs(300);

/// One discovery key for each authorized client that has enrolled.
pub type PairedKeys = std::collections::BTreeMap<iroh::EndpointId, DiscoveryKey>;

/// Rotate names on a timer and when the paired keys change. The listener restarts publication
/// when iroh reports an address change. Dropping the last sender withdraws all names.
pub async fn publish(port: NonZeroU16, keys: watch::Receiver<PairedKeys>) -> io::Result<()> {
    rotate(port, keys, advertise).await
}

async fn rotate<F: Future<Output = io::Result<()>>>(
    port: NonZeroU16,
    mut keys: watch::Receiver<PairedKeys>,
    advertise: impl Fn(NonZeroU16, Vec<String>) -> F,
) -> io::Result<()> {
    while keys.has_changed().is_ok() {
        let names = keys.borrow_and_update().values().map(|key| key.name(port)).collect::<io::Result<Vec<_>>>()?;
        if names.is_empty() {
            if keys.changed().await.is_err() {
                break;
            }
            continue;
        }
        tokio::select! {
            changed = keys.changed() => if changed.is_err() { break; },
            result = tokio::time::timeout(ROTATE_AFTER, advertise(port, names)) => {
                if let Ok(result) = result { return result; }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use tokio::sync::mpsc;

    use super::*;

    #[tokio::test(start_paused = true)]
    async fn no_service_is_published_without_an_authorized_device_or_a_live_hub() {
        let (change, saved) = watch::channel(PairedKeys::new());
        let advertise = |_, _| std::future::ready(Err(io::Error::other("unexpected advertisement")));
        let idle = rotate(NonZeroU16::MIN, saved, advertise);
        tokio::pin!(idle);
        tokio::select! {
            biased;
            _ = &mut idle => panic!("empty list advertised or stopped listening for keys"),
            () = std::future::ready(()) => (),
        }
        drop(change);
        idle.await.unwrap();

        let device = iroh::SecretKey::generate().public();
        let (change, saved) = watch::channel(PairedKeys::from([(device, DiscoveryKey::from_bytes([3; 32]))]));
        drop(change);
        rotate(NonZeroU16::MIN, saved, advertise).await.unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn a_revocation_replaces_every_name_without_waiting_for_the_timer() {
        let phone = DiscoveryKey::from_bytes([1; 32]);
        let tablet = DiscoveryKey::from_bytes([2; 32]);
        let phone_id = iroh::SecretKey::generate().public();
        let tablet_id = iroh::SecretKey::generate().public();
        let (change, keys) = watch::channel(PairedKeys::from([(phone_id, phone.clone()), (tablet_id, tablet.clone())]));
        let (send, mut names) = mpsc::channel(1);
        let port = NonZeroU16::new(5555).unwrap();
        let task = tokio::spawn(rotate(port, keys, move |_, records| {
            let (active, ended) = watch::channel(());
            send.try_send((records, ended)).unwrap();
            async move {
                let _active = active;
                std::future::pending().await
            }
        }));

        let (start, _) = names.recv().await.unwrap();
        assert_eq!(start.len(), 2);
        assert!(start.iter().any(|name| phone.recognize(name.as_bytes()) == Some(port)));
        tokio::time::advance(ROTATE_AFTER).await;
        let (rotated, prior) = names.recv().await.unwrap();
        assert!(rotated.iter().all(|name| !start.contains(name)));

        let revoked = tokio::time::Instant::now();
        change.send_modify(|keys| {
            keys.remove(&phone_id);
        });
        let (remaining, last) = names.recv().await.unwrap();
        assert_eq!(revoked.elapsed(), Duration::ZERO);
        assert!(prior.has_changed().is_err());
        assert_eq!(remaining.len(), 1);
        assert!(!rotated.contains(&remaining[0]));
        assert_eq!(phone.recognize(remaining[0].as_bytes()), None);
        assert_eq!(tablet.recognize(remaining[0].as_bytes()), Some(port));
        drop(change);
        task.await.unwrap().unwrap();
        assert!(last.has_changed().is_err());
        assert_eq!(revoked.elapsed(), Duration::ZERO);
    }
}
