use dioxus::prelude::*;
use ptcgp_db_core::save_data::Theme;
use ptcgp_db_core::{AppSettings, ProfileStore};

use crate::app::{AppStorage, schedule_save};
use crate::components::icons::GitHubIcon;
use crate::components::toggle::Toggle;

const APP_VERSION: &str = env!("PTCGP_APP_VERSION");
const GIT_HASH: &str = env!("PTCGP_GIT_HASH");

// ---------------------------------------------------------------------------
// Persistence helper
// ---------------------------------------------------------------------------

fn persist_settings(
    settings: Signal<AppSettings>,
    store: Signal<Option<ProfileStore<AppStorage>>>,
) {
    let current = settings.read().clone();
    let storage = store.read().as_ref().map(|s| s.storage().clone());
    if let Some(storage) = storage {
        spawn(async move {
            if let Err(e) = current.save(&storage).await {
                tracing::error!("settings save failed: {e}");
            }
        });
    }
    // Trigger Drive sync so changed settings are included in the next auto-save bundle.
    schedule_save();
}

// ---------------------------------------------------------------------------
// Setting row (label + description + toggle)
// ---------------------------------------------------------------------------

#[component]
fn SettingToggle(
    label: &'static str,
    description: &'static str,
    checked: bool,
    on_change: EventHandler<bool>,
) -> Element {
    rsx! {
        div { class: "flex items-center justify-between py-4",
            div { class: "flex-1 pr-8",
                p { class: "text-sm font-medium text-gray-900 dark:text-gray-100",
                    "{label}"
                }
                p { class: "text-sm text-gray-500 dark:text-gray-400 mt-0.5", "{description}" }
            }
            Toggle { checked, on_change }
        }
    }
}

/// Applies the image-caching setting, deleting the cache when it is turned off.
///
/// Extracted from the toggle's handler because `dx fmt` mangles multi-line closures used as
/// RSX props.
#[cfg(target_arch = "wasm32")]
fn set_image_caching(
    enabled: bool,
    mut settings: Signal<AppSettings>,
    store: Signal<Option<ProfileStore<AppStorage>>>,
    mut image_cache: crate::image_cache::ImageCache,
) {
    settings.write().set_cache_images(enabled);
    persist_settings(settings, store);
    if !enabled {
        // Release the object URLs first so nothing keeps displaying a revoked blob, then drop
        // the stored bytes. Re-enabling rescans from scratch.
        image_cache.reset();
        spawn(async move { crate::image_cache::delete_all().await });
    }
}

// ---------------------------------------------------------------------------
// Offline images
// ---------------------------------------------------------------------------

/// Formats a byte count for display, e.g. `"1.4 GB"` or `"230 MB"`.
#[cfg(target_arch = "wasm32")]
fn format_size(bytes: u64) -> String {
    const MB: f64 = 1_000_000.0;
    let mb = bytes as f64 / MB;
    if mb >= 1000.0 {
        format!("{:.1} GB", mb / 1000.0)
    } else {
        format!("{mb:.0} MB")
    }
}

/// How many images are saved locally, with a button to download the rest for offline use.
///
/// The download runs in the background and carries on if the user leaves this page.
#[cfg(target_arch = "wasm32")]
#[component]
fn OfflineImages() -> Element {
    use crate::image_cache::{ImageCache, cancel_download, start_download};
    use ptcgp_db_data::Image;

    let cache = use_context::<ImageCache>();
    // Both subscribe, so this re-renders as the scan finishes and as each download lands. The
    // saved count below is read without subscribing, and kept current by those re-renders.
    let ready = cache.ready();
    let progress = cache.download_progress();

    let total = Image::ALL.len();
    let total_bytes: u64 = Image::ALL.iter().map(|i| u64::from(i.bytes())).sum();
    let (saved, saved_bytes) = Image::ALL
        .iter()
        .filter(|i| cache.is_known(i.url()))
        .fold((0usize, 0u64), |(n, b), i| {
            (n + 1, b + u64::from(i.bytes()))
        });

    let status = if !ready {
        "Checking saved images…".to_string()
    } else if progress.running {
        format!(
            "Downloading {} of {} images ({} of {})",
            progress.done,
            progress.total,
            format_size(progress.done_bytes),
            format_size(progress.total_bytes),
        )
    } else if saved == total {
        format!(
            "All {total} images are saved ({}).",
            format_size(total_bytes)
        )
    } else {
        format!(
            "{saved} of {total} images saved ({} of {}).",
            format_size(saved_bytes),
            format_size(total_bytes),
        )
    };
    let percent = if progress.total_bytes == 0 {
        0.0
    } else {
        progress.done_bytes as f64 * 100.0 / progress.total_bytes as f64
    };
    let problem = if progress.running {
        None
    } else if progress.gave_up {
        Some(
            "Downloading stopped after repeated failures. Your device may be out of storage, or offline.",
        )
    } else if progress.failed > 0 {
        Some("Some images could not be downloaded. Try again to fetch the rest.")
    } else {
        None
    };

    rsx! {
        div { class: "py-4 space-y-3",
            div { class: "flex items-center justify-between gap-4",
                div { class: "flex-1",
                    p { class: "text-sm font-medium text-gray-900 dark:text-gray-100",
                        "Download all images for offline use"
                    }
                    p { class: "text-sm text-gray-500 dark:text-gray-400 mt-0.5",
                        "{status}"
                    }
                }
                if progress.running {
                    button {
                        r#type: "button",
                        class: "shrink-0 px-3 py-1.5 text-sm rounded-md border \
                                border-gray-300 dark:border-gray-600 \
                                text-gray-700 dark:text-gray-300 \
                                hover:bg-gray-100 dark:hover:bg-gray-700",
                        onclick: move |_| cancel_download(cache),
                        "Stop"
                    }
                } else if ready && saved < total {
                    button {
                        r#type: "button",
                        class: "shrink-0 px-3 py-1.5 text-sm rounded-md bg-blue-600 text-white hover:bg-blue-700",
                        onclick: move |_| start_download(cache),
                        "Download all"
                    }
                }
            }
            if progress.running {
                div { class: "h-2 rounded-full bg-gray-200 dark:bg-gray-700 overflow-hidden",
                    div {
                        class: "h-full bg-blue-600 transition-[width]",
                        style: "width: {percent:.1}%",
                    }
                }
            }
            if let Some(problem) = problem {
                p { class: "text-xs text-amber-700 dark:text-amber-400 bg-amber-50 dark:bg-amber-900/20 rounded p-2",
                    "{problem}"
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Settings page
// ---------------------------------------------------------------------------

#[component]
pub fn SettingsPage() -> Element {
    let mut settings = use_context::<Signal<AppSettings>>();
    let store = use_context::<Signal<Option<ProfileStore<AppStorage>>>>();
    let (theme, ignore_unobtainable, ignore_premium, ignore_gold, merge_dupes) = {
        let s = settings.read();
        (
            s.theme(),
            s.ignore_unobtainable_sets(),
            s.ignore_premium_mission(),
            s.ignore_gold_shop(),
            s.merge_duplicate_printings(),
        )
    };

    #[cfg(target_arch = "wasm32")]
    let drive_section = rsx! {
        crate::drive::DriveSyncSection {}
    };
    #[cfg(not(target_arch = "wasm32"))]
    let drive_section = rsx! {};

    // Web only: the cache lives in browser storage, so there is nothing to offer elsewhere.
    #[cfg(target_arch = "wasm32")]
    let images_section = {
        let image_cache = use_context::<crate::image_cache::ImageCache>();
        let cache_images = settings.read().cache_images();
        // A denied persistent-storage request still leaves a working cache, so the setting stays
        // on; say plainly that the browser may reclaim it rather than implying it is broken.
        let evictable = cache_images && image_cache.ready() && !image_cache.is_persistent();
        rsx! {
            section {
                h2 { class: "text-xs font-semibold uppercase tracking-wider \
                              text-gray-500 dark:text-gray-400 mb-3",
                    "Images"
                }
                div { class: "bg-white dark:bg-gray-800 rounded-lg border \
                              border-gray-200/80 dark:border-gray-700/80 px-4 \
                              divide-y divide-gray-100 dark:divide-gray-700 shadow-md dark:shadow-[0_4px_20px_rgba(0,0,0,0.55)] dark:ring-1 dark:ring-white/[0.06]",
                    SettingToggle {
                        label: "Cache images locally",
                        description: "Keep downloaded card and set images in browser storage so they load instantly on later visits. Images are kept until you turn this off, which deletes them.",
                        checked: cache_images,
                        on_change: move |v| set_image_caching(v, settings, store, image_cache),
                    }
                    if cache_images {
                        OfflineImages {}
                    }
                    if evictable {
                        div { class: "py-3",
                            p { class: "text-xs text-amber-700 dark:text-amber-400 bg-amber-50 dark:bg-amber-900/20 rounded p-2",
                                "Your browser declined persistent storage, so images are still cached but may be cleared when disk space runs low. Anything cleared is simply downloaded again. To keep them permanently, allow persistent storage for this site in your browser settings."
                            }
                        }
                    }
                }
            }
        }
    };
    #[cfg(not(target_arch = "wasm32"))]
    let images_section = rsx! {};

    rsx! {
        div { class: "max-w-2xl mx-auto p-6 space-y-6",
            h1 { class: "text-2xl font-bold text-gray-900 dark:text-gray-100", "Settings" }
            {drive_section}

            // ── Appearance ──────────────────────────────────────────────────
            section {
                h2 { class: "text-xs font-semibold uppercase tracking-wider \
                              text-gray-500 dark:text-gray-400 mb-3",
                    "Appearance"
                }
                div { class: "bg-white dark:bg-gray-800 rounded-lg border \
                              border-gray-200/80 dark:border-gray-700/80 p-4 shadow-md dark:shadow-[0_4px_20px_rgba(0,0,0,0.55)] dark:ring-1 dark:ring-white/[0.06]",
                    div { class: "flex flex-col sm:flex-row sm:items-center sm:justify-between gap-3",
                        div {
                            p { class: "text-sm font-medium text-gray-900 dark:text-gray-100",
                                "Theme"
                            }
                            p { class: "text-sm text-gray-500 dark:text-gray-400 mt-0.5",
                                "Dark, light, or follow the system preference"
                            }
                        }
                        // Three-way segmented button
                        div { class: "self-start sm:self-auto flex rounded-md overflow-hidden \
                                      border border-gray-200 dark:border-gray-600",
                            for (label, value) in [("System", Theme::System), ("Light", Theme::Light), ("Dark", Theme::Dark)] {
                                button {
                                    r#type: "button",
                                    onclick: move |_| {
                                        settings.write().set_theme(value);
                                        persist_settings(settings, store);
                                    },
                                    class: if theme == value { "px-3 py-1.5 text-sm font-medium bg-blue-600 text-white shadow-inner" } else { "px-3 py-1.5 text-sm font-medium text-gray-700 dark:text-gray-300 \
                                         bg-white dark:bg-gray-800 \
                                         hover:bg-gray-100 dark:hover:bg-gray-700 \
                                         shadow-sm active:shadow-none active:translate-y-px" },
                                    "{label}"
                                }
                            }
                        }
                    }
                }
            }

            // ── Collection ─────────────────────────────────────────────────
            section {
                h2 { class: "text-xs font-semibold uppercase tracking-wider \
                              text-gray-500 dark:text-gray-400 mb-3",
                    "Collection"
                }
                div { class: "bg-white dark:bg-gray-800 rounded-lg border \
                              border-gray-200/80 dark:border-gray-700/80 px-4 \
                              divide-y divide-gray-100 dark:divide-gray-700 shadow-md dark:shadow-[0_4px_20px_rgba(0,0,0,0.55)] dark:ring-1 dark:ring-white/[0.06]",
                    SettingToggle {
                        label: "Merge duplicate printings",
                        description: "Count reprinted cards as a single logical card; owned counts are summed across all versions.",
                        checked: merge_dupes,
                        on_change: move |v| {
                            settings.write().set_merge_duplicate_printings(v);
                            persist_settings(settings, store);
                        },
                    }
                }
            }

            {images_section}

            // ── Filters ────────────────────────────────────────────────────
            section {
                h2 { class: "text-xs font-semibold uppercase tracking-wider \
                              text-gray-500 dark:text-gray-400 mb-3",
                    "Filters"
                }
                div { class: "bg-white dark:bg-gray-800 rounded-lg border \
                              border-gray-200/80 dark:border-gray-700/80 px-4 \
                              divide-y divide-gray-100 dark:divide-gray-700 shadow-md dark:shadow-[0_4px_20px_rgba(0,0,0,0.55)] dark:ring-1 dark:ring-white/[0.06]",
                    SettingToggle {
                        label: "Ignore unobtainable sets",
                        description: "Hide retired sets from the catalog, completion stats, and all probability calculations.",
                        checked: ignore_unobtainable,
                        on_change: move |v| {
                            settings.write().set_ignore_unobtainable_sets(v);
                            persist_settings(settings, store);
                        },
                    }
                    SettingToggle {
                        label: "Ignore Premium Mission cards",
                        description: "Exclude Premium Mission cards from the catalog, completion counts, and analysis.",
                        checked: ignore_premium,
                        on_change: move |v| {
                            settings.write().set_ignore_premium_mission(v);
                            persist_settings(settings, store);
                        },
                    }
                    SettingToggle {
                        label: "Ignore Gold Shop cards",
                        description: "Exclude Gold Shop cards from the catalog, completion counts, and analysis.",
                        checked: ignore_gold,
                        on_change: move |v| {
                            settings.write().set_ignore_gold_shop(v);
                            persist_settings(settings, store);
                        },
                    }
                }
            }

            // ── About ───────────────────────────────────────────────────────
            section {
                h2 { class: "text-xs font-semibold uppercase tracking-wider \
                              text-gray-500 dark:text-gray-400 mb-3",
                    "About"
                }
                div { class: "space-y-3",
                    // App identity card
                    div { class: "bg-white dark:bg-gray-800 rounded-lg border \
                                  border-gray-200/80 dark:border-gray-700/80 p-4 \
                                  shadow-md dark:shadow-[0_4px_20px_rgba(0,0,0,0.55)] \
                                  dark:ring-1 dark:ring-white/[0.06]",
                        div { class: "flex items-start justify-between gap-4",
                            div { class: "min-w-0",
                                p { class: "text-sm font-semibold text-gray-900 dark:text-gray-100",
                                    "ptcgp-db"
                                }
                                p { class: "text-xs text-gray-500 dark:text-gray-400 mt-0.5 font-mono",
                                    "{APP_VERSION} · {GIT_HASH}"
                                }
                                div { class: "flex items-center gap-2 mt-2",
                                    a {
                                        href: "https://github.com/Vociferix/ptcgp-db/blob/master/LICENSE",
                                        target: "_blank",
                                        rel: "noopener noreferrer",
                                        class: "text-xs text-gray-500 dark:text-gray-400 \
                                                hover:text-gray-900 dark:hover:text-gray-100 \
                                                transition-colors",
                                        "Apache 2.0"
                                    }
                                    span { class: "text-gray-300 dark:text-gray-600 select-none",
                                        "·"
                                    }
                                    a {
                                        href: "https://github.com/Vociferix/ptcgp-db/issues",
                                        target: "_blank",
                                        rel: "noopener noreferrer",
                                        class: "text-xs text-gray-500 dark:text-gray-400 \
                                                hover:text-gray-900 dark:hover:text-gray-100 \
                                                transition-colors",
                                        "Report an issue"
                                    }
                                }
                            }
                            a {
                                href: "https://github.com/Vociferix/ptcgp-db",
                                target: "_blank",
                                rel: "noopener noreferrer",
                                class: "flex items-center gap-1.5 flex-shrink-0 \
                                        text-xs text-gray-500 dark:text-gray-400 \
                                        hover:text-gray-900 dark:hover:text-gray-100 \
                                        transition-colors mt-0.5",
                                GitHubIcon { class: "w-4 h-4" }
                                "GitHub"
                            }
                        }
                    }
                    // Disclaimer
                    div { class: "bg-white dark:bg-gray-800 rounded-lg border \
                                  border-gray-200/80 dark:border-gray-700/80 p-4 \
                                  shadow-md dark:shadow-[0_4px_20px_rgba(0,0,0,0.55)] \
                                  dark:ring-1 dark:ring-white/[0.06]",
                        p { class: "text-xs text-gray-500 dark:text-gray-400 leading-relaxed",
                            "The literal and graphical information presented in this application \
                            about Pokémon Trading Card Game Pocket, including card data, text and \
                            images, is copyright The Pokémon Company, DeNA Co., Ltd., and/or \
                            Creatures, Inc. This application is not produced by, endorsed by, \
                            supported by, or affiliated with any of those copyright holders."
                        }
                    }
                }
            }
        }
    }
}
