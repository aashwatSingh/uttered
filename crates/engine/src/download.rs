//! Fetches one archive, whatever the network does, and unpacks it on the way.

use crate::catalogue::ModelSpec;
use crate::files::remove_file_patiently;
use crate::store::{disk_error, CancelToken, DownloadProgress, Phase};
use crate::unpack::{unpack, Arrival, UnpackError};
use crate::{EngineError, ErrorKind, Result};
use reqwest::header::{CONTENT_RANGE, CONTENT_TYPE, RANGE};
use reqwest::StatusCode;
use std::fs::{File, OpenOptions};
use std::io::{Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// How long to put up with trouble.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Patience {
    /// Attempts in a row that bring no new data.
    pub attempts: u32,
    /// Wait after the first failure. Doubles each time, up to 15 seconds.
    pub first_wait: Duration,
    /// Silence on an open connection.
    pub stall: Duration,
}

impl Default for Patience {
    fn default() -> Self {
        Self {
            attempts: 7,
            first_wait: Duration::from_secs(1),
            stall: Duration::from_secs(30),
        }
    }
}

const REPORT_EVERY: Duration = Duration::from_millis(100);

pub(crate) struct Fetch<'a> {
    pub spec: &'static ModelSpec,
    pub partial: &'a Path,
    pub staging: &'a Path,
    pub cancel: &'a CancelToken,
    pub progress: &'a (dyn Fn(DownloadProgress) + Sync),
    pub patience: Patience,
}

/// Why one attempt ended without the whole file.
enum Trouble {
    /// Worth another try.
    Again(EngineError),
    /// This address will not work. Try the next one.
    Elsewhere(EngineError),
    /// No use going on.
    Stop(EngineError),
}

impl Fetch<'_> {
    /// Leaves the finished model in `staging`.
    pub fn run(&self) -> Result<()> {
        // A half-finished file may stem from an archive that was replaced since,
        // or may have been damaged. Then one clean start is worth it.
        let resumed = self.partial.metadata().is_ok_and(|m| m.len() > 0);
        match self.run_once() {
            Err(e) if resumed && e.kind() == ErrorKind::BadDownload => {
                remove_file_patiently(self.partial).map_err(|e| disk_error(&e))?;
                self.run_once()
            }
            other => other,
        }
    }

    fn run_once(&self) -> Result<()> {
        let arrival = Arrival::default();
        let report = Reporter::new(self);
        // Lets the download stop early when the archive turns out bad.
        let unpacker_done = AtomicBool::new(false);
        std::thread::scope(|scope| {
            let mut file = OpenOptions::new()
                .create(true)
                .truncate(false)
                .read(true)
                .write(true)
                .open(self.partial)
                .map_err(|e| disk_error(&e))?;
            let have = file.seek(SeekFrom::End(0)).map_err(|e| disk_error(&e))?;
            // Longer than it can be: useless.
            let have = if have > self.spec.archive_bytes {
                file.set_len(0).and_then(|()| file.rewind()).map_err(|e| disk_error(&e))?;
                0
            } else {
                have
            };
            arrival.advance(have);

            let worker = scope.spawn(|| {
                let seen = |bytes| report.unpacked(bytes);
                let result = unpack(self.spec, self.partial, &arrival, self.staging, &seen);
                unpacker_done.store(true, Ordering::SeqCst);
                result
            });
            let (arrival, report, unpacker_done) = (&arrival, &report, &unpacker_done);
            // A thread of its own, so that this also works when the caller is
            // inside an async runtime.
            let fetched = scope
                .spawn(move || {
                    let runtime = tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                        .map_err(|e| failed_to_start(&e))?;
                    runtime.block_on(self.fetch(file, have, arrival, report, unpacker_done))
                })
                .join()
                .unwrap_or_else(|_| Err(failed_to_start(&"the download thread panicked")));
            if fetched.is_err() {
                arrival.abandon();
            }
            while !worker.is_finished() {
                if self.cancel.is_cancelled() {
                    arrival.abandon();
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            let unpacked = worker
                .join()
                .unwrap_or_else(|_| Err(UnpackError::Bad("the unpacker panicked".into())));
            if self.cancel.is_cancelled() {
                return Err(cancelled());
            }
            match (fetched, unpacked) {
                // What the unpacker found is the better explanation.
                (_, Err(UnpackError::Bad(detail))) => {
                    let _ = remove_file_patiently(self.partial);
                    Err(unexpected_file().with_detail(detail))
                }
                (_, Err(UnpackError::Disk(e))) => Err(disk_error(&e)),
                (Err(e), _) => Err(e),
                (Ok(()), Err(UnpackError::Abandoned)) => Err(cancelled()),
                (Ok(()), Ok(())) => Ok(()),
            }
        })
    }

    async fn fetch(
        &self,
        mut file: File,
        mut have: u64,
        arrival: &Arrival,
        report: &Reporter<'_>,
        unpacker_done: &AtomicBool,
    ) -> Result<()> {
        // Uses the proxy and the certificates the system is set up with.
        let client = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .user_agent(concat!("Uttered/", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|e| failed_to_start(&e))?;
        report.received(have);
        let mut urls = self.spec.urls.iter();
        let mut url = *urls.next().ok_or_else(|| failed_to_start(&"no address"))?;
        let mut failures = 0;
        while have < self.spec.archive_bytes {
            if unpacker_done.load(Ordering::SeqCst) {
                return Ok(()); // The unpacker says why.
            }
            let before = have;
            let result =
                self.attempt(&client, url, &mut file, &mut have, arrival, report, unpacker_done).await;
            let trouble = match result {
                Ok(()) => continue,
                Err(trouble) => trouble,
            };
            failures = if have > before { 1 } else { failures + 1 };
            let error = match trouble {
                Trouble::Stop(error) => return Err(error),
                Trouble::Elsewhere(error) => {
                    match urls.next() {
                        Some(next) => url = next,
                        None => return Err(error),
                    }
                    failures = 0;
                    continue;
                }
                Trouble::Again(error) => error,
            };
            if failures >= self.patience.attempts {
                match urls.next() {
                    Some(next) => {
                        url = next;
                        failures = 0;
                    }
                    None => return Err(error),
                }
            }
            let wait = self.patience.first_wait * 2u32.pow((failures.max(1) - 1).min(10));
            self.pause(wait.min(Duration::from_secs(15))).await?;
        }
        Ok(())
    }

    /// One request. `Ok` when the file is complete.
    #[allow(clippy::too_many_arguments)]
    async fn attempt(
        &self,
        client: &reqwest::Client,
        url: &str,
        file: &mut File,
        have: &mut u64,
        arrival: &Arrival,
        report: &Reporter<'_>,
        unpacker_done: &AtomicBool,
    ) -> Result<(), Trouble> {
        let total = self.spec.archive_bytes;
        let mut request = client.get(url);
        if *have > 0 {
            request = request.header(RANGE, format!("bytes={have}-"));
        }
        let mut response = self.patiently(request.send(), unreachable).await?;

        let status = response.status();
        let size = response.content_length();
        match status {
            StatusCode::PARTIAL_CONTENT => {
                let range = response.headers().get(CONTENT_RANGE).and_then(|v| v.to_str().ok());
                match range.and_then(parse_range) {
                    Some((start, all)) if start == *have && all.is_none_or(|n| n == total) => {}
                    Some((_, Some(all))) if all != total => {
                        return Err(Trouble::Elsewhere(unexpected_file().with_detail(format!(
                            "the server has {all} bytes, expected {total}"
                        ))));
                    }
                    // Not the part we asked for. Ask for everything instead.
                    _ => {
                        return Err(self.rewind(file, have).unwrap_or_else(|| {
                            Trouble::Again(server_trouble("wrong part of the file"))
                        }));
                    }
                }
            }
            StatusCode::OK => {
                let page = response
                    .headers()
                    .get(CONTENT_TYPE)
                    .and_then(|v| v.to_str().ok())
                    .is_some_and(|t| t.starts_with("text/html"));
                if page {
                    return Err(Trouble::Stop(EngineError::new(
                        ErrorKind::Network,
                        "This network answered with a web page instead of the model. Sign in to the network in a browser, then try again.",
                    )));
                }
                if size.is_some_and(|n| n != total) {
                    return Err(Trouble::Elsewhere(unexpected_file().with_detail(format!(
                        "the server has {} bytes, expected {total}",
                        size.unwrap_or(0)
                    ))));
                }
                // The server cannot continue in the middle and sends it all again.
                if *have > 0 {
                    if let Some(trouble) = self.rewind(file, have) {
                        return Err(trouble);
                    }
                }
            }
            StatusCode::RANGE_NOT_SATISFIABLE => {
                return Err(self
                    .rewind(file, have)
                    .unwrap_or_else(|| Trouble::Again(server_trouble(status))));
            }
            _ if status.is_server_error()
                || status == StatusCode::TOO_MANY_REQUESTS
                || status == StatusCode::REQUEST_TIMEOUT =>
            {
                return Err(Trouble::Again(server_trouble(status)));
            }
            _ => return Err(Trouble::Elsewhere(server_trouble(status))),
        }

        loop {
            if unpacker_done.load(Ordering::SeqCst) {
                return Err(Trouble::Stop(cancelled()));
            }
            let Some(chunk) = self.patiently(response.chunk(), connection_lost).await? else { break };
            if *have + chunk.len() as u64 > total {
                return Err(Trouble::Elsewhere(
                    unexpected_file().with_detail("the server sends more than the file"),
                ));
            }
            file.write_all(&chunk).map_err(|e| Trouble::Stop(disk_error(&e)))?;
            *have += chunk.len() as u64;
            arrival.advance(*have);
            report.received(*have);
        }
        if *have < total {
            return Err(Trouble::Again(connection_lost("the connection ended early")));
        }
        Ok(())
    }

    /// Goes back to the start of the file but keeps what is in it: the same
    /// bytes are written again, so the unpacker need not notice.
    fn rewind(&self, file: &mut File, have: &mut u64) -> Option<Trouble> {
        *have = 0;
        file.seek(SeekFrom::Start(0)).err().map(|e| Trouble::Stop(disk_error(&e)))
    }

    /// Waits for the network, but not for ever, and not after a cancel.
    /// `failure` makes the error, because systems name the same trouble in
    /// different ways: offline can be a refusal, a timeout or a failed lookup.
    async fn patiently<T>(
        &self,
        work: impl std::future::Future<Output = reqwest::Result<T>>,
        failure: fn(&str) -> EngineError,
    ) -> Result<T, Trouble> {
        let mut work = std::pin::pin!(work);
        let started = Instant::now();
        loop {
            match tokio::time::timeout(Duration::from_millis(100), &mut work).await {
                Ok(Ok(value)) => return Ok(value),
                Ok(Err(e)) => return Err(explain(&e, failure)),
                Err(_) if self.cancel.is_cancelled() => return Err(Trouble::Stop(cancelled())),
                Err(_) if started.elapsed() > self.patience.stall => {
                    return Err(Trouble::Again(failure("no answer for a while")));
                }
                Err(_) => {}
            }
        }
    }

    async fn pause(&self, length: Duration) -> Result<()> {
        let until = Instant::now() + length;
        while Instant::now() < until {
            if self.cancel.is_cancelled() {
                return Err(cancelled());
            }
            let left = until.saturating_duration_since(Instant::now());
            tokio::time::sleep(left.min(Duration::from_millis(50))).await;
        }
        Ok(())
    }
}

/// `bytes 100-199/200` gives the start and, unless it is `*`, the full size.
fn parse_range(value: &str) -> Option<(u64, Option<u64>)> {
    let (range, total) = value.strip_prefix("bytes ")?.split_once('/')?;
    Some((range.split_once('-')?.0.trim().parse().ok()?, total.trim().parse().ok()))
}

/// Sends progress, but not too often.
struct Reporter<'a> {
    fetch: &'a Fetch<'a>,
    received: AtomicU64,
    last: Mutex<Option<Instant>>,
}

impl<'a> Reporter<'a> {
    fn new(fetch: &'a Fetch<'a>) -> Self {
        Self { fetch, received: AtomicU64::new(0), last: Mutex::new(None) }
    }

    fn received(&self, bytes: u64) {
        self.received.store(bytes, Ordering::Relaxed);
        self.send(Phase::Downloading, bytes);
    }

    /// Unpacking runs along with the download and only shows once that is done.
    fn unpacked(&self, bytes: u64) {
        if self.received.load(Ordering::Relaxed) >= self.fetch.spec.archive_bytes {
            self.send(Phase::Unpacking, bytes);
        }
    }

    fn send(&self, phase: Phase, bytes: u64) {
        let total = self.fetch.spec.archive_bytes;
        {
            let mut last = self.last.lock().unwrap_or_else(|p| p.into_inner());
            if bytes < total && last.is_some_and(|at| at.elapsed() < REPORT_EVERY) {
                return;
            }
            *last = Some(Instant::now());
        }
        (self.fetch.progress)(DownloadProgress {
            id: self.fetch.spec.id.into(),
            received_bytes: bytes,
            total_bytes: total,
            phase,
            error: None,
        });
    }
}

fn explain(error: &reqwest::Error, failure: fn(&str) -> EngineError) -> Trouble {
    let mut text = error.to_string();
    let mut source = std::error::Error::source(error);
    while let Some(e) = source {
        text = format!("{text}: {e}");
        source = e.source();
    }
    let lower = text.to_lowercase();
    if lower.contains("certificate") {
        return Trouble::Stop(
            EngineError::new(
                ErrorKind::Network,
                "The connection to the download server is not trusted. Check the date and time of this computer, or try another network.",
            )
            .with_detail(text),
        );
    }
    Trouble::Again(failure(&text))
}

/// Nothing came back at all.
fn unreachable(detail: &str) -> EngineError {
    EngineError::new(
        ErrorKind::Network,
        "The download server cannot be reached. Check your internet connection and try again.",
    )
    .with_detail(detail)
}

fn connection_lost(detail: &str) -> EngineError {
    EngineError::new(
        ErrorKind::Network,
        "The connection was lost. Try again to go on where it stopped.",
    )
    .with_detail(detail)
}

fn server_trouble(detail: impl std::fmt::Display) -> EngineError {
    EngineError::new(
        ErrorKind::Network,
        "The download is not available right now. Try again later.",
    )
    .with_detail(detail)
}

fn unexpected_file() -> EngineError {
    EngineError::new(
        ErrorKind::BadDownload,
        "The downloaded file is not the one Uttered expects, so it was not installed. Try again, or look for a new version of Uttered.",
    )
}

fn failed_to_start(detail: &dyn std::fmt::Display) -> EngineError {
    EngineError::new(ErrorKind::Internal, "The download could not start.").with_detail(detail)
}

fn cancelled() -> EngineError {
    EngineError::new(ErrorKind::Cancelled, "The download was cancelled.")
}
