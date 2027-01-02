//! Experiment: can we see and press things quickly through UI Automation? Prints what it measures.
#![cfg_attr(not(windows), allow(dead_code))]

#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
mod more;

#[cfg(windows)]
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    unsafe { more::init() };
    let section = args.first().map(String::as_str).unwrap_or("all");
    let dir = args.get(1).cloned().unwrap_or_else(|| "spike/hands".into());
    let dir = std::fs::canonicalize(&dir).unwrap_or_else(|_| dir.clone().into());
    let dir = dir.to_string_lossy().trim_start_matches(r"\\?\").to_string();
    if section == "all" {
        // Every section is a process of its own, with a limit: one stuck window loses one section.
        let me = std::env::current_exe().unwrap();
        for s in ["form", "dialog", "hang", "notepad", "explorer", "settings", "start", "apps", "edge-local", "edge-wiki", "edge-issues", "capture", "elevated"] {
            println!("\n===== {s} =====");
            let t = std::time::Instant::now();
            let mut child = std::process::Command::new(&me).args([s, &dir]).spawn().unwrap();
            loop {
                if let Ok(Some(status)) = child.try_wait() {
                    println!("({s}: {status}, {:.1}s)", t.elapsed().as_secs_f32());
                    break;
                }
                if t.elapsed().as_secs() > 150 {
                    let _ = child.kill();
                    println!("({s}: KILLED after 150 s)");
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            more::cleanup();
        }
        return;
    }
    if let Err(e) = unsafe { more::run(section, &dir, &args) } {
        println!("FAILED {section}: {e}");
    }
}
