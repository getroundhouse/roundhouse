//! The hub on this machine admits the app by its public key, which the app lists in the hub's data directory. Where the
//! credential store refuses the key, such as on a Linux desktop with no secret service, the app keeps it in a file of
//! its own, as the command line does.

use std::path::Path;

use gpui_kit::App;
use local_hub::{ClientKey, ClientKeys, KeyGiven};

use super::saved_hubs::client_key_credential;

const FILE: &str = "desktop";

/// Has every client of this process use the app's key from now on. A client that connects before it's read waits for
/// it.
pub(crate) fn start(data: &Path, cx: &mut App) {
    let (keys, given) = ClientKeys::given_or_in_file(FILE);
    if !local_hub::use_client_keys(keys) {
        return;
    }
    let credential = client_key_credential(data);
    cx.spawn(async move |cx| {
        let outcome = read_or_make(&credential, &given, cx).await;
        if let Err(why) = outcome {
            tracing::warn!(
                name: "app.client_key_in_a_file",
                error = format!("{why:#}"),
                "The credential store wouldn't give the app's key, so it keeps one in a file"
            );
            given.refuse();
        }
    })
    .detach();
}

async fn read_or_make(credential: &str, given: &KeyGiven, cx: &mut gpui_kit::AsyncApp) -> anyhow::Result<()> {
    let reading = cx.update(|cx| cx.read_credentials(credential));
    if let Some((_, text)) = reading.await? {
        given.give(ClientKey::from_text(&String::from_utf8(text)?)?);
        return Ok(());
    }
    let key = ClientKey::make();
    let writing = cx.update(|cx| cx.write_credentials(credential, "client key", key.to_text().as_bytes()));
    writing.await?;
    given.give(key);
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    #[test]
    fn the_key_is_kept_apart_for_each_data_directory() {
        let installed = client_key_credential(Path::new("/installed"));

        assert_ne!(installed, client_key_credential(Path::new("/checkout")));
        assert_eq!(installed, client_key_credential(Path::new("/installed")));
        assert!(installed.ends_with("/client-key"));
    }
}
