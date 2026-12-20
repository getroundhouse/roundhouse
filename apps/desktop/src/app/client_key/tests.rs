use std::path::Path;

use crate::app::saved_hubs::client_key_credential;

/// A development checkout, or any other data directory, never uses the installed app's key.
#[test]
fn the_key_is_kept_apart_for_each_data_directory() {
    let installed = client_key_credential(Path::new("/installed"));

    assert_ne!(installed, client_key_credential(Path::new("/checkout")));
    assert_eq!(installed, client_key_credential(Path::new("/installed")));
    assert!(installed.ends_with("/client-key"));
}
