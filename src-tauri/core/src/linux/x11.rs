//! Small helpers around the X connection.
pub type XError = Box<dyn std::error::Error + Send + Sync>;

pub fn session_is_wayland() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some()
        && std::env::var("XDG_SESSION_TYPE").is_ok_and(|t| t == "wayland")
}
