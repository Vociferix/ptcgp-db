//! Downloading every image ahead of time, for offline use.

use dioxus::core::spawn_forever;
use dioxus::prelude::*;
use futures_util::{StreamExt, stream};
use ptcgp_db_data::Image;

use super::{ImageCache, store};

/// Downloads in flight at once. Enough to keep the connection busy without crowding out the
/// images the page itself is loading.
const CONCURRENCY: usize = 4;

/// Consecutive failures that end a run. A full storage quota or a lost connection fails every
/// remaining image, so retrying thousands of them would only waste time.
const MAX_CONSECUTIVE_FAILURES: u32 = 10;

/// State of a "download all images" run.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DownloadProgress {
    /// Whether a run is in progress.
    pub running: bool,
    /// Set by [`cancel_download`]; the run stops at the next finished image.
    pub cancel_requested: bool,
    /// Images this run set out to fetch: those not already cached when it started.
    pub total: usize,
    /// Images fetched and stored so far.
    pub done: usize,
    /// Images that failed to download or store.
    pub failed: usize,
    /// Sum of the sizes of `total` images.
    pub total_bytes: u64,
    /// Sum of the sizes of `done` images.
    pub done_bytes: u64,
    /// Whether the run ended early after [`MAX_CONSECUTIVE_FAILURES`] failures in a row.
    pub gave_up: bool,
}

/// Starts downloading every image in [`Image::ALL`] that is not already cached.
///
/// Runs in the root scope, so it carries on if the user leaves the page that started it.
/// Does nothing if a run is already in progress or the cache has not finished loading.
pub fn start_download(mut cache: ImageCache) {
    if cache.download.peek().running || !*cache.ready.peek() {
        return;
    }
    let missing: Vec<&'static Image> = Image::ALL
        .iter()
        .filter(|image| !cache.is_known(image.url()))
        .collect();
    cache.download.set(DownloadProgress {
        running: true,
        total: missing.len(),
        total_bytes: missing.iter().map(|image| u64::from(image.bytes())).sum(),
        ..DownloadProgress::default()
    });

    spawn_forever(async move {
        let mut results = stream::iter(missing)
            .map(|image| async move { (image, store(image.url()).await) })
            .buffer_unordered(CONCURRENCY);
        let mut consecutive_failures = 0;
        while let Some((image, stored)) = results.next().await {
            if stored {
                consecutive_failures = 0;
                cache.mark_known(image.url());
            } else {
                consecutive_failures += 1;
            }
            let mut progress = cache.download.write();
            if stored {
                progress.done += 1;
                progress.done_bytes += u64::from(image.bytes());
            } else {
                progress.failed += 1;
            }
            if consecutive_failures >= MAX_CONSECUTIVE_FAILURES {
                progress.gave_up = true;
                break;
            }
            if progress.cancel_requested {
                break;
            }
        }
        // Dropping the stream abandons any downloads still in flight.
        drop(results);
        let mut progress = cache.download.write();
        progress.running = false;
        progress.cancel_requested = false;
    });
}

/// Asks a running download to stop. Images already stored stay cached.
pub fn cancel_download(mut cache: ImageCache) {
    if cache.download.peek().running {
        cache.download.write().cancel_requested = true;
    }
}
