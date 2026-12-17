//! Cache Storage access on the web, and no-op stand-ins everywhere else.
//!
//! Entries are stored under a synthetic request URL built from the image's
//! [`content_key`](super::content_key), never under the CDN URL: Cache Storage ignores fragments
//! when matching, and the point is that one stored copy serves every URL with that content.

#[cfg(target_arch = "wasm32")]
mod imp {
    use std::collections::HashSet;

    use ptcgp_db_data::Image;
    use wasm_bindgen::JsCast;
    use wasm_bindgen_futures::JsFuture;
    use web_sys::{Blob, Cache, CacheStorage, Request, RequestInit, RequestMode, Response, Url};

    use crate::image_cache::content_key;

    /// The Cache Storage entry holding every image, whatever commit its URL names.
    const CACHE_NAME: &str = "ptcgp-image-content";

    /// Prefix of the per-version caches earlier builds kept, one per image-set tag. Deleted on
    /// sight: their contents are keyed by URL, which this cache no longer uses.
    const LEGACY_PREFIX: &str = "ptcgp-images-";

    /// Origin of the synthetic request URLs entries are stored under. `.invalid` is reserved, so
    /// it can never be a real host; nothing is ever fetched from it.
    const KEY_ORIGIN: &str = "https://image-cache.invalid/";

    /// The request URL an image with this key is stored under.
    fn storage_url(key: &str) -> String {
        if key.contains("://") {
            // An image with no hash is keyed by its full URL.
            key.to_string()
        } else {
            format!("{KEY_ORIGIN}{key}")
        }
    }

    fn cache_storage() -> Option<CacheStorage> {
        web_sys::window()?.caches().ok()
    }

    async fn open() -> Option<Cache> {
        let storage = cache_storage()?;
        JsFuture::from(storage.open(CACHE_NAME))
            .await
            .ok()?
            .dyn_into::<Cache>()
            .ok()
    }

    /// Deletes the caches earlier builds kept per image-set version.
    async fn delete_legacy_caches(storage: &CacheStorage) {
        let Ok(keys) = JsFuture::from(storage.keys()).await else {
            return;
        };
        let Ok(names) = keys.dyn_into::<js_sys::Array>() else {
            return;
        };
        for name in names.iter() {
            if let Some(name) = name.as_string()
                && name.starts_with(LEGACY_PREFIX)
            {
                let _ = JsFuture::from(storage.delete(&name)).await;
            }
        }
    }

    /// Reads which images are cached, after clearing out what no current image uses.
    ///
    /// Deletes the legacy per-version caches, then every entry whose key no image in
    /// [`Image::ALL`] has (a superseded version of a changed image, or one the data dropped).
    /// Returns the keys that remain.
    pub async fn scan() -> HashSet<String> {
        let mut known = HashSet::new();
        let Some(storage) = cache_storage() else {
            return known;
        };
        delete_legacy_caches(&storage).await;

        let Some(cache) = open().await else {
            return known;
        };
        let Ok(keys) = JsFuture::from(cache.keys()).await else {
            return known;
        };
        let Ok(requests) = keys.dyn_into::<js_sys::Array>() else {
            return known;
        };
        let referenced: HashSet<&str> = Image::ALL.iter().map(|i| content_key(i.url())).collect();
        for request in requests.iter() {
            let Ok(request) = request.dyn_into::<Request>() else {
                continue;
            };
            let url = request.url();
            let key = url.strip_prefix(KEY_ORIGIN).unwrap_or(&url);
            if referenced.contains(key) {
                known.insert(key.to_string());
            } else {
                let _ = JsFuture::from(cache.delete_with_request(&request)).await;
            }
        }
        known
    }

    /// Reads the image at `url` back from the cache as an object URL the DOM can display.
    pub async fn object_url(url: &str) -> Option<String> {
        let cache = open().await?;
        let found = JsFuture::from(cache.match_with_str(&storage_url(content_key(url))))
            .await
            .ok()?;
        // A miss resolves to `undefined`, which fails this cast.
        let response = found.dyn_into::<Response>().ok()?;
        let blob = JsFuture::from(response.blob().ok()?)
            .await
            .ok()?
            .dyn_into::<Blob>()
            .ok()?;
        Url::create_object_url_with_blob(&blob).ok()
    }

    /// Fetches the image at `url` and stores it. Returns whether it is now cached.
    ///
    /// Fetched with CORS rather than the default `no-cors` an `<img>` would use: jsDelivr sends
    /// `access-control-allow-origin: *`, so the response is not opaque and counts its real size
    /// against the storage quota instead of a multi-megabyte padding figure.
    pub async fn store(url: &str) -> bool {
        let Some(window) = web_sys::window() else {
            return false;
        };
        let Some(cache) = open().await else {
            return false;
        };
        let init = RequestInit::new();
        init.set_mode(RequestMode::Cors);
        let Ok(response) = JsFuture::from(window.fetch_with_str_and_init(url, &init)).await else {
            return false;
        };
        let Ok(response) = response.dyn_into::<Response>() else {
            return false;
        };
        if !response.ok() {
            return false;
        }
        JsFuture::from(cache.put_with_str(&storage_url(content_key(url)), &response))
            .await
            .is_ok()
    }

    /// Deletes every cached image, including any legacy per-version caches.
    pub async fn delete_all() {
        let Some(storage) = cache_storage() else {
            return;
        };
        let _ = JsFuture::from(storage.delete(CACHE_NAME)).await;
        delete_legacy_caches(&storage).await;
    }

    /// Asks the browser not to evict this origin's storage.
    ///
    /// Chrome decides from engagement heuristics without prompting; Firefox prompts. A denial
    /// is not an error — the cache still works, it is just evictable.
    pub async fn ensure_persistence() -> bool {
        let Some(window) = web_sys::window() else {
            return false;
        };
        let storage = window.navigator().storage();

        // Check first so an already-granted origin is never prompted again.
        if let Ok(promise) = storage.persisted()
            && let Ok(granted) = JsFuture::from(promise).await
            && granted.is_truthy()
        {
            return true;
        }

        let Ok(promise) = storage.persist() else {
            return false;
        };
        JsFuture::from(promise)
            .await
            .is_ok_and(|granted| granted.is_truthy())
    }

    /// Releases an object URL so its blob can be freed.
    pub fn revoke(object_url: &str) {
        let _ = Url::revoke_object_url(object_url);
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod imp {
    use std::collections::HashSet;

    /// No-op: nothing is ever cached off the web, so no image is known.
    pub async fn scan() -> HashSet<String> {
        HashSet::new()
    }

    /// No-op: never cached, so never resolvable.
    pub async fn object_url(_url: &str) -> Option<String> {
        None
    }

    /// No-op: reports that nothing was stored, so images load from the network.
    pub async fn store(_url: &str) -> bool {
        false
    }

    /// No-op: there is no cache to delete.
    pub async fn delete_all() {}

    /// No-op: storage persistence is a browser concept. Reports "not persistent".
    pub async fn ensure_persistence() -> bool {
        false
    }

    /// No-op: there are no object URLs to release.
    pub fn revoke(_object_url: &str) {}
}

pub use imp::{delete_all, ensure_persistence, object_url, revoke, scan, store};
