//! Windows 10 and 11.
mod clipboard;
mod insert;
mod uia;

pub fn desktop() -> std::sync::Arc<dyn crate::desktop::Desktop> {
    std::sync::Arc::new(insert::WindowsDesktop::new())
}
