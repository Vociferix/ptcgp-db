//! Completed-transfer history section components for the Trade page.
//!
//! Each tab (Shares, Trades, Pack Points) shows a collapsible "Completed (N)" section above the
//! active list. Every entry can be undone (counts reversed) or dismissed (removed without
//! reversal).

use dioxus::prelude::*;
use ptcgp_db_core::ProfileStore;
use ptcgp_db_core::save_data::CardVersionId;
use ptcgp_db_data::CardVersion;

use crate::app::{AppStorage, CompletedTransfer, schedule_save};
use crate::components::icons::{Check, ChevronDown, ChevronUp, XMark};

use super::rows::CardPanel;
use super::{CARD_CLS, COST_PILL_CLS};

// ---------------------------------------------------------------------------
// Shared styling constants
// ---------------------------------------------------------------------------

const UNDO_BTN_CLS: &str = "px-3 py-1.5 text-xs font-medium rounded-md \
    border border-blue-600 text-blue-600 \
    hover:bg-blue-50 dark:border-blue-400 dark:text-blue-400 \
    dark:hover:bg-blue-950/30 shadow-sm active:shadow-none active:translate-y-px";

const DISMISS_BTN_CLS: &str = "p-1.5 rounded text-gray-400 hover:text-gray-600 dark:text-gray-500 \
    dark:hover:text-gray-300 hover:bg-gray-100 dark:hover:bg-gray-700";

const COMPLETED_ROW_CLS: &str = "p-4 border-b border-gray-100 dark:border-gray-700 \
    last:border-0 bg-green-50/60 dark:bg-green-950/20";

const CHECK_BADGE_CLS: &str = "shrink-0 w-8 h-8 flex items-center justify-center \
    rounded-full bg-green-100 dark:bg-green-900/40";

// ---------------------------------------------------------------------------
// Section header
// ---------------------------------------------------------------------------

fn section_header(count: usize, mut expanded: Signal<bool>) -> Element {
    let exp = *expanded.read();
    let border = if exp {
        "border-b border-gray-100 dark:border-gray-700"
    } else {
        ""
    };
    rsx! {
        button {
            r#type: "button",
            class: "w-full flex items-center justify-between px-4 py-2.5 \
                    bg-green-50 dark:bg-green-950/30 {border} \
                    text-sm font-medium text-green-800 dark:text-green-300 \
                    hover:bg-green-100 dark:hover:bg-green-900/40",
            onclick: move |_| expanded.toggle(),
            span { "Completed ({count})" }
            if exp {
                ChevronUp { class: "w-4 h-4 text-green-600 dark:text-green-400" }
            } else {
                ChevronDown { class: "w-4 h-4 text-green-600 dark:text-green-400" }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Completed share section
// ---------------------------------------------------------------------------

/// Collapsible section listing completed share transfers for the current session.
///
/// Renders nothing when no share transfers exist in `history`.
#[component]
pub(super) fn CompletedShareSection(
    history: Signal<Vec<CompletedTransfer>>,
    dest_name: String,
) -> Element {
    let expanded = use_signal(|| true);

    let h = history.read();
    let shares: Vec<(u64, usize, Option<usize>, String)> = h
        .iter()
        .rev()
        .filter_map(|t| {
            if let CompletedTransfer::Share {
                id,
                cv_id,
                source_taken_id,
                source_name,
                ..
            } = t
            {
                Some((*id, *cv_id, *source_taken_id, source_name.clone()))
            } else {
                None
            }
        })
        .collect();
    drop(h);

    if shares.is_empty() {
        return rsx! {};
    }

    let count = shares.len();

    rsx! {
        div { class: "{CARD_CLS} overflow-hidden mb-3",
            {section_header(count, expanded)}
            if *expanded.read() {
                for (id, cv_id, source_taken_id, source_name) in shares {
                    CompletedShareRow {
                        key: "{id}",
                        transfer_id: id,
                        cv_id,
                        source_taken_id,
                        source_name,
                        dest_name: dest_name.clone(),
                        history,
                    }
                }
            }
        }
    }
}

/// One row in the completed share history. Shows the card panel, source/dest, and undo/dismiss.
#[component]
fn CompletedShareRow(
    transfer_id: u64,
    cv_id: usize,
    source_taken_id: Option<usize>,
    source_name: String,
    dest_name: String,
    mut history: Signal<Vec<CompletedTransfer>>,
) -> Element {
    let mut store = use_context::<Signal<Option<ProfileStore<AppStorage>>>>();
    let source_for_undo = source_name.clone();
    let dest_for_undo = dest_name.clone();

    let on_undo = use_callback(move |e: Event<MouseData>| {
        e.stop_propagation();
        let mut s = store.write();
        if let Some(st) = s.as_mut() {
            // Return the copy to the version it was taken from, which may be a duplicate.
            if let Some(taken) = source_taken_id {
                let _ = st.add_copy(&source_for_undo, CardVersionId(taken));
            }
            let _ = st.take_copy(&dest_for_undo, &CardVersion::ALL[cv_id]);
        }
        drop(s);
        schedule_save();
        history.write().retain(|t| t.id() != transfer_id);
    });

    let on_dismiss = use_callback(move |e: Event<MouseData>| {
        e.stop_propagation();
        history.write().retain(|t| t.id() != transfer_id);
    });

    rsx! {
        div { class: "{COMPLETED_ROW_CLS}",
            // Mobile header (hidden sm+)
            div { class: "sm:hidden flex items-center gap-2 mb-3",
                span { class: "{CHECK_BADGE_CLS}",
                    Check { class: "w-4 h-4 text-green-600 dark:text-green-400" }
                }
                div { class: "flex-1 min-w-0 text-xs",
                    span { class: "font-medium text-gray-800 dark:text-gray-200", "{source_name}" }
                    span { class: "text-gray-400 dark:text-gray-500", " → " }
                    span { class: "font-medium text-gray-800 dark:text-gray-200", "{dest_name}" }
                }
                div { class: "flex items-center gap-1.5 shrink-0",
                    button {
                        r#type: "button",
                        class: "{UNDO_BTN_CLS}",
                        onclick: move |e| on_undo.call(e),
                        "Undo"
                    }
                    button {
                        r#type: "button",
                        class: "{DISMISS_BTN_CLS}",
                        onclick: move |e| on_dismiss.call(e),
                        XMark { class: "w-4 h-4" }
                    }
                }
            }
            // Body: check badge + card panel + desktop sidebar
            div { class: "flex items-start gap-3",
                span { class: "hidden sm:flex {CHECK_BADGE_CLS}",
                    Check { class: "w-4 h-4 text-green-600 dark:text-green-400" }
                }
                div { class: "flex-1 min-w-0",
                    CardPanel { cv_id }
                }
                div { class: "hidden sm:flex flex-col items-end gap-1.5 shrink-0 min-w-[11rem]",
                    div { class: "flex items-center gap-1.5",
                        button {
                            r#type: "button",
                            class: "{UNDO_BTN_CLS}",
                            onclick: move |e| on_undo.call(e),
                            "Undo"
                        }
                        button {
                            r#type: "button",
                            class: "{DISMISS_BTN_CLS}",
                            onclick: move |e| on_dismiss.call(e),
                            XMark { class: "w-4 h-4" }
                        }
                    }
                    div { class: "text-xs text-right",
                        span { class: "text-gray-500 dark:text-gray-400", "Source: " }
                        span { class: "font-medium text-gray-800 dark:text-gray-200",
                            "{source_name}"
                        }
                    }
                    div { class: "text-xs text-right",
                        span { class: "text-gray-500 dark:text-gray-400", "Dest: " }
                        span { class: "font-medium text-gray-800 dark:text-gray-200",
                            "{dest_name}"
                        }
                    }
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Completed trade section
// ---------------------------------------------------------------------------

/// One completed trade as listed: id, card B, card A, the versions B and A were taken from (see
/// `CompletedTransfer::Trade`), and the source profile.
type TradeEntry = (u64, usize, usize, Option<usize>, Option<usize>, String);

/// Collapsible section listing completed trade transfers for the current session.
///
/// Renders nothing when no trade transfers exist in `history`.
#[component]
pub(super) fn CompletedTradeSection(
    history: Signal<Vec<CompletedTransfer>>,
    dest_name: String,
) -> Element {
    let expanded = use_signal(|| true);

    let h = history.read();
    let trades: Vec<TradeEntry> = h
        .iter()
        .rev()
        .filter_map(|t| {
            if let CompletedTransfer::Trade {
                id,
                cv_b_id,
                cv_a_id,
                b_taken_id,
                a_taken_id,
                source_name,
                ..
            } = t
            {
                Some((
                    *id,
                    *cv_b_id,
                    *cv_a_id,
                    *b_taken_id,
                    *a_taken_id,
                    source_name.clone(),
                ))
            } else {
                None
            }
        })
        .collect();
    drop(h);

    if trades.is_empty() {
        return rsx! {};
    }

    let count = trades.len();

    rsx! {
        div { class: "{CARD_CLS} overflow-hidden mb-3",
            {section_header(count, expanded)}
            if *expanded.read() {
                for (id, cv_b_id, cv_a_id, b_taken_id, a_taken_id, source_name) in trades {
                    CompletedTradeRow {
                        key: "{id}",
                        transfer_id: id,
                        cv_b_id,
                        cv_a_id,
                        b_taken_id,
                        a_taken_id,
                        source_name,
                        dest_name: dest_name.clone(),
                        history,
                    }
                }
            }
        }
    }
}

/// One row in the completed trade history. Shows both card panels and undo/dismiss.
#[component]
fn CompletedTradeRow(
    transfer_id: u64,
    cv_b_id: usize,
    cv_a_id: usize,
    b_taken_id: Option<usize>,
    a_taken_id: Option<usize>,
    source_name: String,
    dest_name: String,
    mut history: Signal<Vec<CompletedTransfer>>,
) -> Element {
    let mut store = use_context::<Signal<Option<ProfileStore<AppStorage>>>>();
    let source_for_undo = source_name.clone();
    let dest_for_undo = dest_name.clone();

    let on_undo = use_callback(move |e: Event<MouseData>| {
        e.stop_propagation();
        let mut s = store.write();
        if let Some(st) = s.as_mut() {
            // Each copy goes back to the version it was taken from, which may be a duplicate.
            // Reverse: dest returns card_b, source takes it back.
            let _ = st.take_copy(&dest_for_undo, &CardVersion::ALL[cv_b_id]);
            if let Some(taken) = b_taken_id {
                let _ = st.add_copy(&source_for_undo, CardVersionId(taken));
            }
            // Reverse: source returns card_a, dest takes it back.
            let _ = st.take_copy(&source_for_undo, &CardVersion::ALL[cv_a_id]);
            if let Some(taken) = a_taken_id {
                let _ = st.add_copy(&dest_for_undo, CardVersionId(taken));
            }
        }
        drop(s);
        schedule_save();
        history.write().retain(|t| t.id() != transfer_id);
    });

    let on_dismiss = use_callback(move |e: Event<MouseData>| {
        e.stop_propagation();
        history.write().retain(|t| t.id() != transfer_id);
    });

    rsx! {
        div { class: "{COMPLETED_ROW_CLS}",
            // Header row: check badge + source→dest + undo/dismiss
            div { class: "flex items-center gap-2 mb-3",
                span { class: "{CHECK_BADGE_CLS}",
                    Check { class: "w-4 h-4 text-green-600 dark:text-green-400" }
                }
                div { class: "flex-1 min-w-0 flex items-center gap-1.5 flex-wrap text-xs",
                    span { class: "font-medium text-gray-800 dark:text-gray-200", "{source_name}" }
                    span { class: "text-gray-400 dark:text-gray-500", "→" }
                    span { class: "font-medium text-gray-800 dark:text-gray-200", "{dest_name}" }
                }
                div { class: "flex items-center gap-1.5 shrink-0",
                    button {
                        r#type: "button",
                        class: "{UNDO_BTN_CLS}",
                        onclick: move |e| on_undo.call(e),
                        "Undo"
                    }
                    button {
                        r#type: "button",
                        class: "{DISMISS_BTN_CLS}",
                        onclick: move |e| on_dismiss.call(e),
                        XMark { class: "w-4 h-4" }
                    }
                }
            }
            // Two-panel card display (no counts — they've changed post-transfer)
            div { class: "grid grid-cols-1 sm:grid-cols-2 gap-3",
                div { class: "bg-green-50 dark:bg-green-950/20 rounded-md p-2",
                    p { class: "text-xs font-semibold text-green-700 dark:text-green-400 mb-2",
                        "You received"
                    }
                    CardPanel { cv_id: cv_b_id }
                }
                div { class: "bg-red-50 dark:bg-red-950/20 rounded-md p-2",
                    p { class: "text-xs font-semibold text-red-700 dark:text-red-400 mb-2",
                        "You gave"
                    }
                    CardPanel { cv_id: cv_a_id }
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Completed purchase section
// ---------------------------------------------------------------------------

/// Collapsible section listing pack point purchases made during the current session.
///
/// Renders nothing when no purchases exist in `history`.
#[component]
pub(super) fn CompletedPurchaseSection(
    history: Signal<Vec<CompletedTransfer>>,
    dest_name: String,
) -> Element {
    let expanded = use_signal(|| true);

    let h = history.read();
    let purchases: Vec<(u64, usize, u32)> = h
        .iter()
        .rev()
        .filter_map(|t| {
            if let CompletedTransfer::Purchase {
                id, cv_id, cost, ..
            } = t
            {
                Some((*id, *cv_id, *cost))
            } else {
                None
            }
        })
        .collect();
    drop(h);

    if purchases.is_empty() {
        return rsx! {};
    }

    let count = purchases.len();

    rsx! {
        div { class: "{CARD_CLS} overflow-hidden mb-3",
            {section_header(count, expanded)}
            if *expanded.read() {
                for (id, cv_id, cost) in purchases {
                    CompletedPurchaseRow {
                        key: "{id}",
                        transfer_id: id,
                        cv_id,
                        cost,
                        dest_name: dest_name.clone(),
                        history,
                    }
                }
            }
        }
    }
}

/// One row in the completed purchase history. Shows the card panel, points spent, and
/// undo/dismiss. Undo removes the copy that the Buy action added.
#[component]
fn CompletedPurchaseRow(
    transfer_id: u64,
    cv_id: usize,
    cost: u32,
    dest_name: String,
    mut history: Signal<Vec<CompletedTransfer>>,
) -> Element {
    let mut store = use_context::<Signal<Option<ProfileStore<AppStorage>>>>();
    let dest_for_undo = dest_name.clone();

    let on_undo = use_callback(move |e: Event<MouseData>| {
        e.stop_propagation();
        let mut s = store.write();
        if let Some(st) = s.as_mut() {
            let _ = st.take_copy(&dest_for_undo, &CardVersion::ALL[cv_id]);
        }
        drop(s);
        schedule_save();
        history.write().retain(|t| t.id() != transfer_id);
    });

    let on_dismiss = use_callback(move |e: Event<MouseData>| {
        e.stop_propagation();
        history.write().retain(|t| t.id() != transfer_id);
    });

    rsx! {
        div { class: "{COMPLETED_ROW_CLS}",
            // Mobile header (hidden sm+)
            div { class: "sm:hidden flex items-center gap-2 mb-3",
                span { class: "{CHECK_BADGE_CLS}",
                    Check { class: "w-4 h-4 text-green-600 dark:text-green-400" }
                }
                div { class: "flex-1 min-w-0",
                    span { class: "{COST_PILL_CLS}", "{cost} pts" }
                }
                div { class: "flex items-center gap-1.5 shrink-0",
                    button {
                        r#type: "button",
                        class: "{UNDO_BTN_CLS}",
                        onclick: move |e| on_undo.call(e),
                        "Undo"
                    }
                    button {
                        r#type: "button",
                        class: "{DISMISS_BTN_CLS}",
                        onclick: move |e| on_dismiss.call(e),
                        XMark { class: "w-4 h-4" }
                    }
                }
            }
            // Body: check badge + card panel + desktop sidebar
            div { class: "flex items-start gap-3",
                span { class: "hidden sm:flex {CHECK_BADGE_CLS}",
                    Check { class: "w-4 h-4 text-green-600 dark:text-green-400" }
                }
                div { class: "flex-1 min-w-0",
                    CardPanel { cv_id }
                }
                div { class: "hidden sm:flex flex-col items-end gap-1.5 shrink-0 min-w-[11rem]",
                    div { class: "flex items-center gap-1.5",
                        button {
                            r#type: "button",
                            class: "{UNDO_BTN_CLS}",
                            onclick: move |e| on_undo.call(e),
                            "Undo"
                        }
                        button {
                            r#type: "button",
                            class: "{DISMISS_BTN_CLS}",
                            onclick: move |e| on_dismiss.call(e),
                            XMark { class: "w-4 h-4" }
                        }
                    }
                    span { class: "{COST_PILL_CLS}", "{cost} pts" }
                }
            }
        }
    }
}
