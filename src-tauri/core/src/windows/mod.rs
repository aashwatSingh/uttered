//! Windows 10 and 11.
mod clipboard;
mod insert;
mod uia;

pub fn desktop() -> std::sync::Arc<dyn crate::desktop::Desktop> {
    std::sync::Arc::new(insert::WindowsDesktop::new())
}

/// This window belongs to a program with more rights than Uttered, whose keys
/// Windows does not show us.
pub(crate) fn hides_keys(window: windows::Win32::Foundation::HWND) -> bool {
    insert::is_above_us(window)
}
