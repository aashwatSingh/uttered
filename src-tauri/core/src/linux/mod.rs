//! Linux only. The team's test bed; Windows is what ships first.
mod clipboard;
mod insert;
pub mod x11;

pub fn desktop() -> std::sync::Arc<dyn crate::desktop::Desktop> {
    if x11::session_is_wayland() {
        log::warn!("desktop: Wayland, so text is shown but not inserted");
        return std::sync::Arc::new(crate::desktop::Nowhere);
    }
    match insert::X11Desktop::open() {
        Ok(d) => std::sync::Arc::new(d),
        Err(e) => {
            log::error!("desktop: no X server: {e}");
            std::sync::Arc::new(crate::desktop::Nowhere)
        }
    }
}
