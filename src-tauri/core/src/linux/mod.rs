//! Linux only. The team's test bed; Windows is what ships first.
pub mod x11;

pub fn desktop() -> std::sync::Arc<dyn crate::desktop::Desktop> {
    std::sync::Arc::new(crate::desktop::Nowhere)
}
