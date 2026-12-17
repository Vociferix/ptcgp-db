//! Durable local cache for the app's remote images.
//!
//! Every image the UI renders comes from jsDelivr, at a URL pinned to the image repository's
//! commit. The browser's HTTP cache is a shared, size-limited pool: with thousands of card
//! images at ~270 KB each, entries are evicted long before the collection is fully local. This
//! module moves images into the Cache Storage API instead, which is quota-backed rather than
//! LRU-evicted, and asks for persistent storage so the browser will not reclaim it.
//!
//! Images are cached by **content**, not URL. Each URL ends in a `#<hash>` fragment naming the
//! file's content (see [`ptcgp_db_data::Image`]). A data update moves every URL to a new commit,
//! but an image whose content did not change keeps its hash, so it is still served from the
//! cache; only changed images are downloaded again. Entries no current image uses are deleted at
//! startup.
//!
//! [`ImageCache`] is the app-wide handle, provided as a context by the root component and read
//! by [`CachedImage`](crate::components::CachedImage). The `download` submodule fetches every
//! image ahead of time for offline use. The platform functions are no-ops off the web, so the same component
//! code compiles for desktop.

// Downloading everything is offered only on the web, where there is a cache to fill.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
mod download;
mod platform;
#[cfg(test)]
mod tests;

use std::collections::{HashMap, HashSet, VecDeque};

use dioxus::prelude::*;

#[cfg(target_arch = "wasm32")]
pub use download::start_download;
pub use download::{DownloadProgress, cancel_download};
pub use platform::{delete_all, ensure_persistence, object_url, revoke, scan, store};

/// Upper bound on object URLs held in memory at once.
///
/// Each one pins its image blob in memory, so this caps resident image data at roughly
/// `MAX_RESOLVED × 270 KB` (~50 MB). It only needs to comfortably exceed the number of images
/// on screen at once; eviction is oldest-first, and anything evicted is simply re-read from
/// disk the next time it is displayed.
const MAX_RESOLVED: usize = 192;

/// A transparent 1×1 GIF, used as the `src` of an image whose bytes are still being read from
/// the cache. Keeping the element an `<img>` with its original classes preserves layout and
/// avoids the broken-image glyph a missing `src` would produce.
pub const PLACEHOLDER_SRC: &str =
    "data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7";

/// The key an image is cached under: its content hash, or the whole URL for an image the data
/// has no hash for (one not yet added to the image repository).
///
/// Borrowed from `url`, so looking an image up allocates nothing.
pub fn content_key(url: &str) -> &str {
    match url.rsplit_once('#') {
        Some((_, hash)) if !hash.is_empty() => hash,
        _ => url,
    }
}

// ---------------------------------------------------------------------------
// Shared state
// ---------------------------------------------------------------------------

/// Session view of the durable cache, keyed by [`content_key`]. Not read reactively — see
/// [`ImageCache`].
#[derive(Default)]
struct CacheInner {
    /// Keys known to be present in Cache Storage, read once at startup.
    known: HashSet<String>,
    /// Object URLs for images already read back from disk this session.
    resolved: HashMap<String, String>,
    /// Insertion order of `resolved`, for oldest-first eviction.
    order: VecDeque<String>,
    /// Whether the one-time startup scan has been claimed.
    scanning: bool,
}

impl CacheInner {
    /// Records an object URL for `key` and returns the one that should be displayed.
    ///
    /// Each mounted image reads its own bytes back, so a second object URL can arrive for a key
    /// that already has one. The duplicate is released and the established URL returned —
    /// returning the released one would leave the caller displaying a revoked blob, which never
    /// loads.
    fn insert_resolved(&mut self, key: &str, object_url: String) -> String {
        if let Some(existing) = self.resolved.get(key) {
            revoke(&object_url);
            return existing.clone();
        }
        self.resolved.insert(key.to_string(), object_url.clone());
        self.order.push_back(key.to_string());
        while self.order.len() > MAX_RESOLVED {
            let Some(oldest) = self.order.pop_front() else {
                break;
            };
            if let Some(stale) = self.resolved.remove(&oldest) {
                revoke(&stale);
            }
        }
        object_url
    }

    /// Drops any object URL held for `key` and stops treating it as cached.
    fn invalidate(&mut self, key: &str) {
        if let Some(object_url) = self.resolved.remove(key) {
            revoke(&object_url);
        }
        self.order.retain(|held| held != key);
        self.known.remove(key);
    }

    /// Releases every object URL and drops all session state.
    fn clear(&mut self) {
        for (_, object_url) in self.resolved.drain() {
            revoke(&object_url);
        }
        self.order.clear();
        self.known.clear();
        // Cleared so re-enabling the setting scans again rather than staying inert.
        self.scanning = false;
    }
}

/// App-wide handle to the image cache.
///
/// Every method takes an image's URL and looks it up by its [`content_key`].
///
/// `ready`, `persistent` and `download` are read reactively: `ready` flips once at startup when
/// the set of cached images has been loaded, and components re-render then. `inner` is accessed
/// without subscribing, so one image resolving does not re-render every other image on screen.
#[derive(Clone, Copy)]
pub struct ImageCache {
    ready: Signal<bool>,
    persistent: Signal<bool>,
    inner: Signal<CacheInner>,
    download: Signal<DownloadProgress>,
}

impl ImageCache {
    /// Creates the handle. Call once, from `use_context_provider`.
    ///
    /// The signals are owned by [`ScopeId::ROOT`] rather than the calling component. Background
    /// store and download tasks run in the root scope so they survive the component that started
    /// them, and a signal owned by a deeper scope cannot legally be written from there — the root
    /// scope is an ancestor of the owner, not a descendant. Owning them at the root also makes
    /// the lifetime genuinely correct: the root outlives every scope that touches them.
    pub fn new() -> Self {
        Self {
            ready: Signal::new_in_scope(false, ScopeId::ROOT),
            persistent: Signal::new_in_scope(false, ScopeId::ROOT),
            inner: Signal::new_in_scope(CacheInner::default(), ScopeId::ROOT),
            download: Signal::new_in_scope(DownloadProgress::default(), ScopeId::ROOT),
        }
    }

    /// Whether the browser granted persistent storage, so cached images are protected from
    /// being reclaimed. Reading this subscribes the caller.
    ///
    /// `false` does **not** mean caching is broken: the cache still works, it is just
    /// best-effort and the browser may clear it when disk space runs low.
    pub fn is_persistent(&self) -> bool {
        *self.persistent.read()
    }

    /// Records whether persistent storage was granted.
    pub fn set_persistent(&mut self, granted: bool) {
        self.persistent.set(granted);
    }

    /// Whether the cached-image set has loaded. Reading this subscribes the caller.
    pub fn ready(&self) -> bool {
        *self.ready.read()
    }

    /// Claims the one-time scan of Cache Storage.
    ///
    /// Returns `false` when a scan is already running, so the caller does nothing.
    pub fn begin_scan(&mut self) -> bool {
        let mut inner = self.inner.write();
        if inner.scanning {
            return false;
        }
        inner.scanning = true;
        true
    }

    /// Records the keys found in Cache Storage (see [`scan`]) and marks the cache ready.
    pub fn set_known(&mut self, known: HashSet<String>) {
        let mut inner = self.inner.write();
        inner.known = known;
        inner.scanning = false;
        drop(inner);
        self.ready.set(true);
    }

    /// Object URL for the image at `url` if it has already been read back this session.
    pub fn resolved(&self, url: &str) -> Option<String> {
        self.inner.peek().resolved.get(content_key(url)).cloned()
    }

    /// Whether the image at `url` is present in Cache Storage.
    pub fn is_known(&self, url: &str) -> bool {
        self.inner.peek().known.contains(content_key(url))
    }

    /// Notes that the image at `url` is now stored in Cache Storage.
    pub fn mark_known(&mut self, url: &str) {
        self.inner
            .write()
            .known
            .insert(content_key(url).to_string());
    }

    /// Forgets the image at `url`, after a read found nothing, so it falls back to the network.
    pub fn forget(&mut self, url: &str) {
        self.inner.write().known.remove(content_key(url));
    }

    /// Discards everything held for the image at `url` — its object URL and its cached status.
    ///
    /// Used when a displayed object URL turns out to be dead: releasing it stops any other image
    /// reusing it, and the image falls back to the network.
    pub fn invalidate(&mut self, url: &str) {
        self.inner.write().invalidate(content_key(url));
    }

    /// Stores an object URL for the image at `url`, evicting the oldest entries past
    /// [`MAX_RESOLVED`].
    ///
    /// Returns the object URL to display, which is not necessarily the one passed in — see
    /// [`CacheInner::insert_resolved`].
    pub fn insert_resolved(&mut self, url: &str, object_url: String) -> String {
        self.inner
            .write()
            .insert_resolved(content_key(url), object_url)
    }

    /// Progress of the current or last `start_download` run. Reading this subscribes the
    /// caller.
    #[cfg(target_arch = "wasm32")]
    pub fn download_progress(&self) -> DownloadProgress {
        *self.download.read()
    }

    /// Drops all session state and releases every object URL, stopping any download in
    /// progress.
    ///
    /// Does not touch Cache Storage — see [`delete_all`] for that.
    pub fn reset(&mut self) {
        cancel_download(*self);
        self.inner.write().clear();
        self.ready.set(false);
        self.persistent.set(false);
    }
}

impl Default for ImageCache {
    fn default() -> Self {
        Self::new()
    }
}
