use protocol::client::machines::MacPermission;

pub(crate) fn full_disk_access() -> MacPermission {
    MacPermission::Unknown
}

pub(crate) fn screen_recording() -> MacPermission {
    MacPermission::Unknown
}

pub(crate) fn control_other_apps() -> MacPermission {
    MacPermission::Unknown
}
