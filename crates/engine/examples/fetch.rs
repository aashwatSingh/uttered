//! Downloads a model the way the app does.
//!
//! ```text
//! cargo run --release -p uttered-engine --example fetch -- parakeet-small models
//! ```

use uttered_engine::{CancelToken, ModelStore, Phase};

fn main() {
    let mut args = std::env::args().skip(1);
    let (Some(id), Some(dir)) = (args.next(), args.next()) else {
        eprintln!("usage: fetch <model id> <folder>");
        std::process::exit(2);
    };
    let started = std::time::Instant::now();
    let last = std::sync::Mutex::new((Phase::Verifying, 0));
    let result = ModelStore::open(dir).and_then(|store| {
        store.download(&id, &CancelToken::new(), &|p| {
            let percent = p.received_bytes * 100 / p.total_bytes.max(1);
            let mut last = last.lock().unwrap();
            // One line for every ten percent.
            if last.0 != p.phase || percent / 10 != last.1 / 10 {
                *last = (p.phase, percent);
                println!("{:5.1} s {:?} {percent}%", started.elapsed().as_secs_f32(), p.phase);
            }
        })
    });
    match result {
        Ok(model) => println!("{}", model.dir.display()),
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    }
}
