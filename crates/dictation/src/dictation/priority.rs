/// User-initiated keeps speech ahead of builds while leaving interactive work on the main thread first.
#[cfg(target_os = "macos")]
pub(super) fn prioritize_speech() {
    // SAFETY: a supported class and relative priority for this calling thread.
    let status = unsafe { libc::pthread_set_qos_class_self_np(libc::qos_class_t::QOS_CLASS_USER_INITIATED, 0) };
    if status != 0 {
        let error = std::io::Error::from_raw_os_error(status);
        tracing::warn!(name: "dictation.priority_failed", %error, "Couldn't raise the priority of dictation");
    }
}

/// Other platforms keep their default scheduling for recognition.
#[cfg(not(target_os = "macos"))]
pub(super) fn prioritize_speech() {}
