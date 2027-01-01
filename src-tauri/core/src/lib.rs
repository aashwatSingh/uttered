//! Uttered without its windows.
pub mod app;
pub mod apps;
mod call;
pub mod desktop;
pub mod files;
pub mod keychain;
pub mod keys;
#[cfg(target_os = "linux")]
pub mod linux;
#[cfg(any(target_os = "windows", test))]
mod loan;
pub mod logfile;
mod media;
#[allow(dead_code)] // Until the thread around it is there.
mod meeting;
mod mic;
pub mod model;
pub mod models;
mod pipeline;
pub mod permissions;
pub mod polish;
pub mod session;
pub mod settings;
pub mod store;
pub mod tone;
pub mod update;
#[cfg(target_os = "windows")]
mod windows;

pub const USER_AGENT: &str = concat!("Uttered/", env!("CARGO_PKG_VERSION"));

/// Certificates come from the system, so that company networks work.
pub fn tls() -> ureq::tls::TlsConfig {
    ureq::tls::TlsConfig::builder().root_certs(ureq::tls::RootCerts::PlatformVerifier).build()
}
