//! Tests for the image cache's session state and content keys.

use super::*;

#[test]
fn content_key_is_the_url_fragment() {
    let url = "https://cdn.jsdelivr.net/gh/o/r@0123abcd/cards/A1/001.png#56f76fe9833fe6b2";
    assert_eq!(content_key(url), "56f76fe9833fe6b2");
}

/// Two builds' URLs for an unchanged image differ only in commit, so they must share a key.
#[test]
fn content_key_ignores_the_commit() {
    let old = "https://cdn.jsdelivr.net/gh/o/r@1111/cards/A1/001.png#56f76fe9833fe6b2";
    let new = "https://cdn.jsdelivr.net/gh/o/r@2222/cards/A1/001.png#56f76fe9833fe6b2";
    assert_eq!(content_key(old), content_key(new));
}

#[test]
fn content_key_falls_back_to_the_url_without_a_hash() {
    let url = "https://cdn.jsdelivr.net/gh/o/r@1111/packs/art/P-C/vol_2.png";
    assert_eq!(content_key(url), url);
    assert_eq!(content_key("https://x/a.png#"), "https://x/a.png#");
}

/// Every image the data lists must have a hash, or it could never be served from the cache.
#[test]
fn every_listed_image_has_a_content_hash() {
    for image in ptcgp_db_data::Image::ALL {
        assert_ne!(content_key(image.url()), image.url(), "{}", image.url());
    }
}

/// Regression: a second object URL arriving for an already-resolved image must not be handed
/// back to the caller. The duplicate is released, so displaying it left the image
/// permanently blank.
#[test]
fn duplicate_resolve_returns_the_established_url() {
    let mut inner = CacheInner::default();
    let first = inner.insert_resolved("https://cdn/a.png", "blob:first".to_string());
    let second = inner.insert_resolved("https://cdn/a.png", "blob:second".to_string());

    assert_eq!(first, "blob:first");
    assert_eq!(
        second, "blob:first",
        "the duplicate is revoked, so the established URL must be returned instead"
    );
    assert_eq!(inner.resolved.len(), 1);
}

#[test]
fn resolve_returns_the_url_it_stored() {
    let mut inner = CacheInner::default();
    let returned = inner.insert_resolved("https://cdn/a.png", "blob:a".to_string());
    assert_eq!(returned, "blob:a");
    assert_eq!(
        inner.resolved.get("https://cdn/a.png").map(String::as_str),
        Some("blob:a")
    );
}

#[test]
fn oldest_resolved_entries_are_evicted_past_the_cap() {
    let mut inner = CacheInner::default();
    for i in 0..MAX_RESOLVED + 10 {
        inner.insert_resolved(&format!("https://cdn/{i}.png"), format!("blob:{i}"));
    }
    assert_eq!(inner.resolved.len(), MAX_RESOLVED);
    assert!(
        !inner.resolved.contains_key("https://cdn/0.png"),
        "the oldest entry should have been evicted"
    );
    let newest = format!("https://cdn/{}.png", MAX_RESOLVED + 9);
    assert!(inner.resolved.contains_key(&newest));
}

/// A dead object URL must be dropped from both maps, so the next render falls back to the
/// network instead of retrying a URL that will fail again.
#[test]
fn invalidate_drops_the_entry_and_its_cached_status() {
    let mut inner = CacheInner::default();
    inner.known.insert("https://cdn/a.png".to_string());
    inner.known.insert("https://cdn/b.png".to_string());
    inner.insert_resolved("https://cdn/a.png", "blob:a".to_string());
    inner.insert_resolved("https://cdn/b.png", "blob:b".to_string());

    inner.invalidate("https://cdn/a.png");

    assert!(!inner.resolved.contains_key("https://cdn/a.png"));
    assert!(!inner.known.contains("https://cdn/a.png"));
    assert!(!inner.order.iter().any(|u| u == "https://cdn/a.png"));
    // Unrelated entries are untouched.
    assert_eq!(
        inner.resolved.get("https://cdn/b.png").map(String::as_str),
        Some("blob:b")
    );
    assert!(inner.known.contains("https://cdn/b.png"));
}

#[test]
fn clear_drops_every_entry_and_lets_a_later_scan_run() {
    let mut inner = CacheInner::default();
    inner.insert_resolved("https://cdn/a.png", "blob:a".to_string());
    inner.known.insert("https://cdn/a.png".to_string());
    inner.scanning = true;

    inner.clear();

    assert!(inner.resolved.is_empty());
    assert!(inner.order.is_empty());
    assert!(inner.known.is_empty());
    assert!(
        !inner.scanning,
        "re-enabling the setting must be able to scan again"
    );
}
