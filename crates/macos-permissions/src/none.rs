use protocol::client::system_permissions::MacOsPermission;

pub(crate) fn full_disk_access() -> MacOsPermission {
    MacOsPermission::Unknown
}

pub(crate) fn screen_recording() -> MacOsPermission {
    MacOsPermission::Unknown
}

pub(crate) fn control_other_apps() -> MacOsPermission {
    MacOsPermission::Unknown
}
