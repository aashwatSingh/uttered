//! What the system lets us do.
use crate::model::*;

pub fn read(keys_problem: bool) -> Permissions {
    Permissions {
        microphone: microphone(),
        accessibility: if keys_problem { AccessPermission::Denied } else { AccessPermission::NotNeeded },
        platform: Platform::current(),
        display_server: display_server(),
    }
}

#[cfg(target_os = "linux")]
fn display_server() -> Option<DisplayServer> {
    Some(if crate::linux::x11::session_is_wayland() { DisplayServer::Wayland } else { DisplayServer::X11 })
}

#[cfg(not(target_os = "linux"))]
fn display_server() -> Option<DisplayServer> {
    None
}

fn microphone() -> MicPermission {
    use uttered_engine::MicrophoneAccess as Access;
    match uttered_engine::microphone_access() {
        Access::Granted => MicPermission::Granted,
        Access::Denied => MicPermission::Denied,
        // Without a switch to read, a microphone that is listed can be used.
        Access::Unknown => match uttered_engine::list_microphones() {
            Ok(list) if !list.is_empty() => MicPermission::Granted,
            _ => MicPermission::Unknown,
        },
    }
}
