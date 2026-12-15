use crate::exchange_parser::{ObservedSlot, ParsedExchangeFrame, SlotStatus};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OrderKey {
    pub want_asset: String,
    pub have_asset: String,
    pub want_total: u64,
    pub have_total: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackedOrder {
    pub key: OrderKey,
    pub status: SlotStatus,
    pub last_received_qty: u64,
    pub last_leftover_qty: u64,
    pub claimed_received: u64,
    pub claimed_leftover: u64,
    pub settled_spent_have: u64,
    pub buying_desaturated: bool,
    pub selling_desaturated: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssetBalance {
    pub asset_id: String,
    pub display_name: String,
    pub free_qty: f64,
    pub locked_qty: f64,
    pub avg_cost_ex: f64,
    pub total_cost_ex: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JournalEntry {
    pub id: String,
    pub timestamp_ms: i64,
    pub kind: String,
    pub spent_asset: Option<String>,
    pub spent_qty: f64,
    pub received_asset: Option<String>,
    pub received_qty: f64,
    #[serde(default)]
    pub realized_pnl_ex: f64,
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WalletSummary {
    pub balances: Vec<AssetBalance>,
    pub journal: Vec<JournalEntry>,
    pub total_net_worth_ex: f64,
    pub total_net_worth_div: f64,
    pub realized_pnl_ex: f64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffDelta {
    pub paused_for_alt_tooltip: bool,
    pub entries_added: Vec<JournalEntry>,
    pub claimed_orders: usize,
    pub partial_claims: usize,
    pub cancelled_refunds: usize,
    pub newly_observed_orders: usize,
}

#[derive(Debug, Clone)]
struct ObservedOrder {
    key: OrderKey,
    status: SlotStatus,
    received_qty: u64,
    leftover_qty: u64,
    buying_desaturated: bool,
    selling_desaturated: bool,
}

fn canonical_asset_id(raw: &str) -> String {
    raw.trim()
        .to_ascii_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect::<String>()
        .split('_')
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("_")
}

fn default_display_name(asset_id: &str) -> String {
    asset_id
        .split('_')
        .filter(|s| !s.is_empty())
        .map(|part| {
            let mut chars = part.chars();
            match chars.next() {
                Some(first) => format!("{}{}", first.to_ascii_uppercase(), chars.as_str()),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn is_exalt_anchor(asset_id: &str) -> bool {
    matches!(asset_id, "exalted_orb" | "exalt" | "exalted" | "ex")
}

fn is_divine_anchor(asset_id: &str) -> bool {
    matches!(asset_id, "divine_orb" | "divine" | "div")
}

fn slot_to_observed_order(slot: &ObservedSlot) -> Option<ObservedOrder> {
    if slot.status == SlotStatus::Empty {
        return None;
    }

    let want_raw = slot
        .want_asset
        .as_deref()
        .or(slot.want_icon_hash.as_deref())
        .unwrap_or("unknown_want");
    let have_raw = slot
        .have_asset
        .as_deref()
        .or(slot.have_icon_hash.as_deref())
        .unwrap_or("unknown_have");

    let want_asset = canonical_asset_id(want_raw);
    let have_asset = canonical_asset_id(have_raw);

    let received_qty = if slot.buying_desaturated {
        0
    } else {
        slot.received_qty.unwrap_or(0)
    };
    let leftover_qty = if slot.selling_desaturated {
        0
    } else {
        slot.leftover_qty.unwrap_or(0)
    };

    let want_total = slot.want_total.unwrap_or(received_qty);
    let have_total = slot.have_total.unwrap_or(leftover_qty);

    Some(ObservedOrder {
        key: OrderKey {
            want_asset,
            have_asset,
            want_total,
            have_total,
        },
        status: slot.status,
        received_qty,
        leftover_qty,
        buying_desaturated: slot.buying_desaturated,
        selling_desaturated: slot.selling_desaturated,
    })
}

/// Computes a matching distance between a previous tracked order and a current observed order
/// within the same `OrderKey` multiset bucket. Returns `0` for an exact unchanged match.
fn transition_cost(prev: &TrackedOrder, curr: &ObservedOrder) -> u64 {
    if prev.status == curr.status
        && prev.last_received_qty == curr.received_qty
        && prev.last_leftover_qty == curr.leftover_qty
        && prev.buying_desaturated == curr.buying_desaturated
        && prev.selling_desaturated == curr.selling_desaturated
    {
        return 0;
    }

    let mut cost = 10u64;

    // Strong match for half-claim (Buying drops to 0 while Selling leftover stays identical)
    if prev.last_leftover_qty == curr.leftover_qty
        && prev.last_received_qty > 0
        && curr.received_qty == 0
        && curr.buying_desaturated
    {
        return 2;
    }

    // Strong match for reverse half-claim (Selling drops to 0 while Buying stays identical)
    if prev.last_received_qty == curr.received_qty
        && prev.last_leftover_qty > 0
        && curr.leftover_qty == 0
        && curr.selling_desaturated
    {
        return 3;
    }

    // Multi-wave partial fill or status upgrade (Listed -> Completed / Cancelled)
    cost += prev.last_received_qty.abs_diff(curr.received_qty);
    cost += prev.last_leftover_qty.abs_diff(curr.leftover_qty);
    if prev.status != curr.status {
        cost += 5;
    }
    cost
}

#[derive(Debug, Clone)]
pub struct LedgerEngine {
    active_orders: Vec<TrackedOrder>,
    balances: HashMap<String, AssetBalance>,
    journal: Vec<JournalEntry>,
    asset_prices_ex: HashMap<String, f64>,
    ex_per_div: f64,
    realized_pnl_ex: f64,
    initialized_board: bool,
}

impl Default for LedgerEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl LedgerEngine {
    pub fn new() -> Self {
        let mut prices = HashMap::new();
        prices.insert("exalted_orb".to_string(), 1.0);
        prices.insert("divine_orb".to_string(), 110.0);
        Self {
            active_orders: Vec::new(),
            balances: HashMap::new(),
            journal: Vec::new(),
            asset_prices_ex: prices,
            ex_per_div: 110.0,
            realized_pnl_ex: 0.0,
            initialized_board: false,
        }
    }

    pub fn set_ex_per_div(&mut self, ex_per_div: f64) {
        if ex_per_div > 0.0 && ex_per_div.is_finite() {
            self.ex_per_div = ex_per_div;
            self.asset_prices_ex
                .insert("divine_orb".to_string(), ex_per_div);
        }
    }

    pub fn set_asset_price_ex(&mut self, asset_id: &str, price_ex: f64) {
        if price_ex >= 0.0 && price_ex.is_finite() {
            let cid = canonical_asset_id(asset_id);
            self.asset_prices_ex.insert(cid.clone(), price_ex);
            if is_divine_anchor(&cid) && price_ex > 0.0 {
                self.ex_per_div = price_ex;
            }
        }
    }

    pub fn price_ex_of(&self, asset_id: &str) -> f64 {
        let cid = canonical_asset_id(asset_id);
        if is_exalt_anchor(&cid) {
            return 1.0;
        }
        if is_divine_anchor(&cid) {
            return self.ex_per_div;
        }
        if let Some(&p) = self.asset_prices_ex.get(&cid) {
            return p;
        }
        if let Some(bal) = self.balances.get(&cid) {
            if bal.avg_cost_ex > 0.0 {
                return bal.avg_cost_ex;
            }
        }
        0.0
    }

    pub fn active_orders(&self) -> &[TrackedOrder] {
        &self.active_orders
    }

    pub fn balance_of(&self, asset_id: &str) -> Option<&AssetBalance> {
        self.balances.get(&canonical_asset_id(asset_id))
    }

    fn ensure_balance(&mut self, asset_id: &str, display_name: Option<&str>) -> &mut AssetBalance {
        let cid = canonical_asset_id(asset_id);
        let default_price = if is_exalt_anchor(&cid) {
            1.0
        } else if is_divine_anchor(&cid) {
            self.ex_per_div
        } else {
            self.asset_prices_ex.get(&cid).copied().unwrap_or(0.0)
        };
        let entry = self
            .balances
            .entry(cid.clone())
            .or_insert_with(|| AssetBalance {
                asset_id: cid.clone(),
                display_name: display_name
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| default_display_name(&cid)),
                free_qty: 0.0,
                locked_qty: 0.0,
                avg_cost_ex: default_price,
                total_cost_ex: 0.0,
            });
        if let Some(dn) = display_name {
            if !dn.trim().is_empty() {
                entry.display_name = dn.to_string();
            }
        }
        entry
    }

    /// Seeds initial wallet balances from the `I Have` wizard or manual inline edits.
    /// Tuple format: `(asset_id, display_name, free_qty)`.
    pub fn seed_wallet_balances(&mut self, seeds: Vec<(String, String, f64)>) {
        let now_ms = chrono::Utc::now().timestamp_millis();
        for (asset_id, display_name, qty) in seeds {
            let cid = canonical_asset_id(&asset_id);
            if cid.is_empty() {
                continue;
            }
            let safe_qty = qty.max(0.0);
            let price_ex = self.price_ex_of(&cid);
            let bal = self.ensure_balance(&cid, Some(&display_name));
            let delta = safe_qty - bal.free_qty;
            bal.free_qty = safe_qty;
            let total_qty = bal.free_qty + bal.locked_qty;
            if bal.avg_cost_ex <= 0.0 && price_ex > 0.0 {
                bal.avg_cost_ex = price_ex;
            }
            bal.total_cost_ex = total_qty * bal.avg_cost_ex;

            if delta.abs() > 1e-9 {
                self.journal.push(JournalEntry {
                    id: Uuid::new_v4().to_string(),
                    timestamp_ms: now_ms,
                    kind: "SEED".to_string(),
                    spent_asset: None,
                    spent_qty: 0.0,
                    received_asset: Some(cid),
                    received_qty: safe_qty,
                    realized_pnl_ex: 0.0,
                    note: format!("Seeded {} balance to {:.2}", display_name, safe_qty),
                });
            }
        }
    }

    pub fn set_balance_free(
        &mut self,
        asset_id: &str,
        display_name: &str,
        free_qty: f64,
        now_ms: i64,
    ) {
        self.set_balance_full(asset_id, display_name, free_qty, None, None, now_ms);
    }

    pub fn record_manual_trade(
        &mut self,
        spent_asset: &str,
        spent_name: &str,
        spent_qty: f64,
        received_asset: &str,
        received_name: &str,
        received_qty: f64,
        note: &str,
        now_ms: i64,
    ) {
        let s_id = canonical_asset_id(spent_asset);
        let r_id = canonical_asset_id(received_asset);
        let s_qty = spent_qty.max(0.0);
        let r_qty = received_qty.max(0.0);
        let s_price_ex = self.price_ex_of(&s_id);
        let r_price_ex = self.price_ex_of(&r_id);

        let s_bal = self.ensure_balance(&s_id, Some(spent_name));
        let s_cost_ex = if s_bal.avg_cost_ex > 0.0 { s_bal.avg_cost_ex } else { s_price_ex };
        s_bal.free_qty = (s_bal.free_qty - s_qty).max(0.0);
        s_bal.total_cost_ex = (s_bal.free_qty + s_bal.locked_qty) * s_bal.avg_cost_ex;

        let spent_val_ex = s_qty * s_cost_ex;
        let recv_val_ex = r_qty * r_price_ex;
        let pnl_ex = if r_price_ex > 0.0 && s_cost_ex > 0.0 {
            recv_val_ex - spent_val_ex
        } else {
            0.0
        };
        self.realized_pnl_ex += pnl_ex;

        let r_bal = self.ensure_balance(&r_id, Some(received_name));
        let prev_qty = r_bal.free_qty + r_bal.locked_qty;
        let new_total_qty = prev_qty + r_qty;
        if new_total_qty > 0.0 && spent_val_ex > 0.0 {
            r_bal.avg_cost_ex = (r_bal.total_cost_ex + spent_val_ex) / new_total_qty;
        } else if r_bal.avg_cost_ex <= 0.0 && r_price_ex > 0.0 {
            r_bal.avg_cost_ex = r_price_ex;
        }
        r_bal.free_qty += r_qty;
        r_bal.total_cost_ex = (r_bal.free_qty + r_bal.locked_qty) * r_bal.avg_cost_ex;

        self.journal.push(JournalEntry {
            id: Uuid::new_v4().to_string(),
            timestamp_ms: now_ms,
            kind: "MANUAL_TRADE".to_string(),
            spent_asset: Some(s_id),
            spent_qty: s_qty,
            received_asset: Some(r_id),
            received_qty: r_qty,
            realized_pnl_ex: pnl_ex,
            note: note.to_string(),
        });
    }

    pub fn set_balance_full(
        &mut self,
        asset_id: &str,
        display_name: &str,
        free_qty: f64,
        locked_qty: Option<f64>,
        avg_cost_ex: Option<f64>,
        now_ms: i64,
    ) {
        let cid = canonical_asset_id(asset_id);
        let safe_qty = free_qty.max(0.0);
        let price_ex = self.price_ex_of(&cid);
        let bal = self.ensure_balance(&cid, Some(display_name));
        let prev = bal.free_qty;
        bal.free_qty = safe_qty;
        if let Some(lq) = locked_qty {
            bal.locked_qty = lq.max(0.0);
        }
        if let Some(cost) = avg_cost_ex {
            if cost >= 0.0 && cost.is_finite() {
                bal.avg_cost_ex = cost;
            }
        } else if bal.avg_cost_ex <= 0.0 && price_ex > 0.0 {
            bal.avg_cost_ex = price_ex;
        }
        bal.total_cost_ex = (bal.free_qty + bal.locked_qty) * bal.avg_cost_ex;

        self.journal.push(JournalEntry {
            id: Uuid::new_v4().to_string(),
            timestamp_ms: now_ms,
            kind: "MANUAL_ADJUST".to_string(),
            spent_asset: None,
            spent_qty: 0.0,
            received_asset: Some(cid),
            received_qty: safe_qty,
            realized_pnl_ex: 0.0,
            note: format!("Manual edit {display_name}: {prev:.2} -> {safe_qty:.2}"),
        });
    }

    /// Loads persisted balances & journal (e.g. on startup from SQLite).
    pub fn restore_state(
        &mut self,
        balances: Vec<AssetBalance>,
        journal: Vec<JournalEntry>,
        realized_pnl_ex: f64,
    ) {
        self.balances.clear();
        for mut b in balances {
            b.asset_id = canonical_asset_id(&b.asset_id);
            self.balances.insert(b.asset_id.clone(), b);
        }
        self.journal = journal;
        self.realized_pnl_ex = realized_pnl_ex;
    }

    pub fn remove_balance(&mut self, asset_id: &str) {
        let cid = canonical_asset_id(asset_id);
        self.balances.remove(&cid);
        self.balances.remove(asset_id);
    }

    pub fn reset_all(&mut self) {
        self.balances.clear();
        self.journal.clear();
        self.active_orders.clear();
        self.realized_pnl_ex = 0.0;
    }

    /// Double-entry settlement for claiming filled `want_asset` units while consuming proportional
    /// locked `have_asset` units. Supports ANY arbitrary PoE 2 currency pair!
    fn settle_fill_claim(
        &mut self,
        want_asset: &str,
        have_asset: &str,
        received_qty: u64,
        spent_have_qty: u64,
        now_ms: i64,
        note: String,
    ) -> JournalEntry {
        let recv_f = received_qty as f64;
        let spent_f = spent_have_qty as f64;

        // 1. Determine Ex-denominated cost basis of the spent `have_asset`
        let have_unit_cost = {
            let fallback_price = self.price_ex_of(have_asset);
            let bal = self.ensure_balance(have_asset, None);
            let unit_cost = if bal.avg_cost_ex > 0.0 {
                bal.avg_cost_ex
            } else {
                fallback_price
            };
            // Release consumed units from locked_qty (if tracked); clamp non-negative
            if bal.locked_qty >= spent_f {
                bal.locked_qty -= spent_f;
            } else {
                let overflow = spent_f - bal.locked_qty;
                bal.locked_qty = 0.0;
                bal.free_qty = (bal.free_qty - overflow).max(0.0);
            }
            bal.total_cost_ex = (bal.free_qty + bal.locked_qty) * unit_cost;
            unit_cost
        };

        let spent_cost_ex = spent_f * have_unit_cost;

        // 2. Credit `want_asset` and update weighted average cost / realized P&L
        let want_market_ex = self.price_ex_of(want_asset);
        let mut pnl_delta_ex = 0.0;

        {
            let bal = self.ensure_balance(want_asset, None);
            bal.free_qty += recv_f;

            if is_exalt_anchor(&bal.asset_id) {
                // Realized directly into Exalt anchor
                if spent_cost_ex > 0.0 {
                    pnl_delta_ex = recv_f - spent_cost_ex;
                }
                bal.avg_cost_ex = 1.0;
                bal.total_cost_ex = bal.free_qty + bal.locked_qty;
            } else if spent_cost_ex > 0.0 {
                // Non-Exalt currency acquired (e.g. Orb of Annulment <-> Vaal Orb, or Splinter <-> Chaos):
                // Carry cost basis forward cleanly via double-entry weighted average cost!
                let new_total_qty = bal.free_qty + bal.locked_qty;
                bal.total_cost_ex += spent_cost_ex;
                if new_total_qty > 0.0 {
                    bal.avg_cost_ex = bal.total_cost_ex / new_total_qty;
                }
            } else if want_market_ex > 0.0 {
                let new_total_qty = bal.free_qty + bal.locked_qty;
                bal.total_cost_ex += recv_f * want_market_ex;
                if new_total_qty > 0.0 {
                    bal.avg_cost_ex = bal.total_cost_ex / new_total_qty;
                }
            }
        }

        self.realized_pnl_ex += pnl_delta_ex;

        let entry = JournalEntry {
            id: Uuid::new_v4().to_string(),
            timestamp_ms: now_ms,
            kind: "CLAIM_FILL".to_string(),
            spent_asset: if spent_have_qty > 0 {
                Some(canonical_asset_id(have_asset))
            } else {
                None
            },
            spent_qty: spent_f,
            received_asset: Some(canonical_asset_id(want_asset)),
            received_qty: recv_f,
            realized_pnl_ex: pnl_delta_ex,
            note,
        };
        self.journal.push(entry.clone());
        entry
    }

    /// Returns unspent/cancelled `have_asset` from `locked_qty` back to `free_qty` with strictly
    /// `0.0` realized P&L.
    fn settle_refund(
        &mut self,
        have_asset: &str,
        refund_qty: u64,
        is_cancelled: bool,
        now_ms: i64,
        note: String,
    ) -> JournalEntry {
        let ref_f = refund_qty as f64;
        let bal = self.ensure_balance(have_asset, None);
        bal.locked_qty = (bal.locked_qty - ref_f).max(0.0);
        bal.free_qty += ref_f;
        bal.total_cost_ex = (bal.free_qty + bal.locked_qty) * bal.avg_cost_ex;

        let entry = JournalEntry {
            id: Uuid::new_v4().to_string(),
            timestamp_ms: now_ms,
            kind: if is_cancelled {
                "ORDER_CANCEL_REFUND".to_string()
            } else {
                "CLAIM_REFUND".to_string()
            },
            spent_asset: None,
            spent_qty: 0.0,
            received_asset: Some(canonical_asset_id(have_asset)),
            received_qty: ref_f,
            realized_pnl_ex: 0.0,
            note,
        };
        self.journal.push(entry.clone());
        entry
    }

    /// Computes how many `have_asset` units were spent for the newly claimed fill wave.
    fn compute_spent_have_for_wave(order: &TrackedOrder, current_leftover: u64) -> u64 {
        let total_spent_so_far = order.key.have_total.saturating_sub(current_leftover);
        total_spent_so_far.saturating_sub(order.settled_spent_have)
    }

    /// Applies a parsed Exchange frame using Content-Fingerprint Multiset Diffing.
    ///
    /// - Pauses completely with zero mutations when `frame.alt_tooltip_active == true`.
    /// - Immune to slot index compaction shifts (`CE2 -> CE3`).
    /// - Handles two-step partial claims (`CE2 -> CE4 -> CE3`) without double-counting.
    /// - Handles `ORDER CANCELLED` refunds (`CE5`) with `0.0` realized P&L.
    /// - Handles multi-wave partial fills without one-shot lockout.
    pub fn apply_frame(&mut self, frame: &ParsedExchangeFrame, now_ms: i64) -> DiffDelta {
        if frame.alt_tooltip_active {
            return DiffDelta {
                paused_for_alt_tooltip: true,
                ..Default::default()
            };
        }

        let current_orders: Vec<ObservedOrder> = frame
            .slots
            .iter()
            .filter_map(slot_to_observed_order)
            .collect();

        // First board snapshot initializes active_orders without falsely charging free_qty
        if !self.initialized_board {
            self.initialized_board = true;
            let mut next_orders = Vec::with_capacity(current_orders.len());
            for obs in current_orders {
                let locked = obs.leftover_qty.max(if obs.status == SlotStatus::Listed {
                    obs.key.have_total
                } else {
                    obs.leftover_qty
                });
                if locked > 0 {
                    let bal = self.ensure_balance(&obs.key.have_asset, None);
                    bal.locked_qty += locked as f64;
                    bal.total_cost_ex = (bal.free_qty + bal.locked_qty) * bal.avg_cost_ex;
                }
                next_orders.push(TrackedOrder {
                    key: obs.key,
                    status: obs.status,
                    last_received_qty: obs.received_qty,
                    last_leftover_qty: obs.leftover_qty,
                    claimed_received: 0,
                    claimed_leftover: 0,
                    settled_spent_have: 0,
                    buying_desaturated: obs.buying_desaturated,
                    selling_desaturated: obs.selling_desaturated,
                });
            }
            let count = next_orders.len();
            self.active_orders = next_orders;
            return DiffDelta {
                newly_observed_orders: count,
                ..Default::default()
            };
        }

        // Group previous and current orders into multiset buckets keyed by OrderKey
        let mut prev_buckets: HashMap<OrderKey, Vec<TrackedOrder>> = HashMap::new();
        for p in std::mem::take(&mut self.active_orders) {
            prev_buckets.entry(p.key.clone()).or_default().push(p);
        }

        let mut curr_buckets: HashMap<OrderKey, Vec<ObservedOrder>> = HashMap::new();
        for c in current_orders {
            curr_buckets.entry(c.key.clone()).or_default().push(c);
        }

        let mut all_keys: Vec<OrderKey> = prev_buckets.keys().cloned().collect();
        for k in curr_buckets.keys() {
            if !prev_buckets.contains_key(k) {
                all_keys.push(k.clone());
            }
        }

        let mut delta = DiffDelta::default();
        let mut next_active: Vec<TrackedOrder> = Vec::new();

        for key in all_keys {
            let prev_list = prev_buckets.remove(&key).unwrap_or_default();
            let curr_list = curr_buckets.remove(&key).unwrap_or_default();

            let mut prev_used = vec![false; prev_list.len()];
            let mut curr_used = vec![false; curr_list.len()];

            // Build all candidate (prev_i, curr_j, cost) pairs and greedily match lowest cost first.
            // Exact matches (cost 0) ALWAYS win first, preventing shifted identical orders from ever mis-pairing!
            let mut pairs: Vec<(u64, usize, usize)> =
                Vec::with_capacity(prev_list.len() * curr_list.len());
            for (pi, p) in prev_list.iter().enumerate() {
                for (ci, c) in curr_list.iter().enumerate() {
                    pairs.push((transition_cost(p, c), pi, ci));
                }
            }
            pairs.sort_by_key(|&(cost, pi, ci)| (cost, pi, ci));

            for (_cost, pi, ci) in pairs {
                if prev_used[pi] || curr_used[ci] {
                    continue;
                }
                prev_used[pi] = true;
                curr_used[ci] = true;

                let mut tracked = prev_list[pi].clone();
                let obs = &curr_list[ci];

                // 1. Detect incremental Buying claim (received_qty dropped, e.g. 10 -> 0 in CE2->CE4 or multi-wave claim)
                if obs.received_qty < tracked.last_received_qty {
                    let claimed_now = tracked.last_received_qty - obs.received_qty;
                    let spent_now = Self::compute_spent_have_for_wave(&tracked, obs.leftover_qty);
                    tracked.claimed_received += claimed_now;
                    tracked.settled_spent_have += spent_now;

                    let entry = self.settle_fill_claim(
                        &tracked.key.want_asset,
                        &tracked.key.have_asset,
                        claimed_now,
                        spent_now,
                        now_ms,
                        format!(
                            "Partial claim +{} {} (spent {} {})",
                            claimed_now, tracked.key.want_asset, spent_now, tracked.key.have_asset
                        ),
                    );
                    delta.entries_added.push(entry);
                    delta.partial_claims += 1;
                }

                // 2. Detect incremental Selling refund claim (leftover dropped to 0 with selling_desaturated,
                // while order did not fill more Buying units — i.e., user clicked the Selling refund box first!)
                if obs.leftover_qty < tracked.last_leftover_qty
                    && obs.selling_desaturated
                    && obs.received_qty <= tracked.last_received_qty
                {
                    let refunded_now = tracked.last_leftover_qty - obs.leftover_qty;
                    tracked.claimed_leftover += refunded_now;
                    let is_cancelled =
                        tracked.status == SlotStatus::Cancelled || obs.status == SlotStatus::Cancelled;
                    let entry = self.settle_refund(
                        &tracked.key.have_asset,
                        refunded_now,
                        is_cancelled,
                        now_ms,
                        format!(
                            "Claimed leftover refund +{} {}",
                            refunded_now, tracked.key.have_asset
                        ),
                    );
                    delta.entries_added.push(entry);
                    if is_cancelled {
                        delta.cancelled_refunds += 1;
                    } else {
                        delta.partial_claims += 1;
                    }
                }

                // 3. Update live tracked state (multi-wave fills where received_qty increased simply update!)
                tracked.status = obs.status;
                tracked.last_received_qty = obs.received_qty;
                tracked.last_leftover_qty = obs.leftover_qty;
                tracked.buying_desaturated = obs.buying_desaturated;
                tracked.selling_desaturated = obs.selling_desaturated;
                next_active.push(tracked);
            }

            // Unmatched previous orders -> DISAPPEARED (fully claimed or cancelled-and-claimed!)
            for (pi, used) in prev_used.into_iter().enumerate() {
                if used {
                    continue;
                }
                let prev = &prev_list[pi];

                if prev.status == SlotStatus::Cancelled {
                    // Cancelled order cleared -> refund remaining have_asset with strictly 0 P&L!
                    let refund = if !prev.selling_desaturated && prev.last_leftover_qty > 0 {
                        prev.last_leftover_qty
                    } else if !prev.selling_desaturated && prev.claimed_leftover == 0 {
                        prev.key.have_total.saturating_sub(prev.settled_spent_have)
                    } else {
                        0
                    };
                    if refund > 0 {
                        let entry = self.settle_refund(
                            &prev.key.have_asset,
                            refund,
                            true,
                            now_ms,
                            format!(
                                "Cancelled order refunded +{} {} (0 P&L)",
                                refund, prev.key.have_asset
                            ),
                        );
                        delta.entries_added.push(entry);
                        delta.cancelled_refunds += 1;
                    }
                    // Edge case: cancelled order also had a small partial fill left unclaimed on Buying side
                    if !prev.buying_desaturated && prev.last_received_qty > 0 {
                        let spent_now =
                            Self::compute_spent_have_for_wave(prev, prev.last_leftover_qty);
                        let entry = self.settle_fill_claim(
                            &prev.key.want_asset,
                            &prev.key.have_asset,
                            prev.last_received_qty,
                            spent_now,
                            now_ms,
                            format!(
                                "Cancelled order partial fill +{} {}",
                                prev.last_received_qty, prev.key.want_asset
                            ),
                        );
                        delta.entries_added.push(entry);
                    }
                    delta.claimed_orders += 1;
                    continue;
                }

                // Completed or Listed order disappeared: settle whatever remains unclaimed!
                if !prev.buying_desaturated && prev.last_received_qty > 0 {
                    let spent_now =
                        Self::compute_spent_have_for_wave(prev, prev.last_leftover_qty);
                    let entry = self.settle_fill_claim(
                        &prev.key.want_asset,
                        &prev.key.have_asset,
                        prev.last_received_qty,
                        spent_now,
                        now_ms,
                        format!(
                            "Claimed order +{} {} (spent {} {})",
                            prev.last_received_qty,
                            prev.key.want_asset,
                            spent_now,
                            prev.key.have_asset
                        ),
                    );
                    delta.entries_added.push(entry);
                }

                if !prev.selling_desaturated && prev.last_leftover_qty > 0 {
                    let entry = self.settle_refund(
                        &prev.key.have_asset,
                        prev.last_leftover_qty,
                        false,
                        now_ms,
                        format!(
                            "Claimed unspent refund +{} {}",
                            prev.last_leftover_qty, prev.key.have_asset
                        ),
                    );
                    delta.entries_added.push(entry);
                }

                delta.claimed_orders += 1;
            }

            // Unmatched current orders -> NEWLY PLACED ORDER
            for (ci, used) in curr_used.into_iter().enumerate() {
                if used {
                    continue;
                }
                let obs = curr_list[ci].clone();
                let lock_qty = obs.key.have_total.max(obs.leftover_qty);
                if lock_qty > 0 {
                    let bal = self.ensure_balance(&obs.key.have_asset, None);
                    let lock_f = lock_qty as f64;
                    bal.free_qty = (bal.free_qty - lock_f).max(0.0);
                    bal.locked_qty += lock_f;
                    bal.total_cost_ex = (bal.free_qty + bal.locked_qty) * bal.avg_cost_ex;

                    let entry = JournalEntry {
                        id: Uuid::new_v4().to_string(),
                        timestamp_ms: now_ms,
                        kind: "ORDER_LOCK".to_string(),
                        spent_asset: Some(obs.key.have_asset.clone()),
                        spent_qty: lock_f,
                        received_asset: None,
                        received_qty: 0.0,
                        realized_pnl_ex: 0.0,
                        note: format!(
                            "Locked {} {} for {} {}",
                            lock_qty, obs.key.have_asset, obs.key.want_total, obs.key.want_asset
                        ),
                    };
                    self.journal.push(entry.clone());
                    delta.entries_added.push(entry);
                }

                next_active.push(TrackedOrder {
                    key: obs.key,
                    status: obs.status,
                    last_received_qty: obs.received_qty,
                    last_leftover_qty: obs.leftover_qty,
                    claimed_received: 0,
                    claimed_leftover: 0,
                    settled_spent_have: 0,
                    buying_desaturated: obs.buying_desaturated,
                    selling_desaturated: obs.selling_desaturated,
                });
                delta.newly_observed_orders += 1;
            }
        }

        self.active_orders = next_active;
        delta
    }

    pub fn summary(&self) -> WalletSummary {
        let mut balances: Vec<AssetBalance> = self.balances.values().cloned().collect();
        balances.sort_by(|a, b| {
            let va = (a.free_qty + a.locked_qty) * self.price_ex_of(&a.asset_id);
            let vb = (b.free_qty + b.locked_qty) * self.price_ex_of(&b.asset_id);
            vb.partial_cmp(&va)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.asset_id.cmp(&b.asset_id))
        });

        let mut total_net_worth_ex = 0.0;
        for b in &balances {
            let total_qty = b.free_qty + b.locked_qty;
            let px = self.price_ex_of(&b.asset_id);
            total_net_worth_ex += total_qty * px;
        }
        let total_net_worth_div = if self.ex_per_div > 0.0 {
            total_net_worth_ex / self.ex_per_div
        } else {
            0.0
        };

        WalletSummary {
            balances,
            journal: self.journal.clone(),
            total_net_worth_ex,
            total_net_worth_div,
            realized_pnl_ex: self.realized_pnl_ex,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capture::ScreenRect;

    fn make_frame(alt: bool, slots: Vec<ObservedSlot>) -> ParsedExchangeFrame {
        let active_slot_count = slots
            .iter()
            .filter(|s| s.status != SlotStatus::Empty)
            .count();
        ParsedExchangeFrame {
            anchor: ScreenRect::new(0, 0, 1040, 1154),
            alt_tooltip_active: alt,
            top_want_name: None,
            top_have_name: None,
            active_slot_count,
            slots,
        }
    }

    #[test]
    fn multi_wave_partial_fill_settles_incrementally_without_lockout() {
        let mut ledger = LedgerEngine::new();
        ledger.set_asset_price_ex("orb_of_annulment", 12.0);
        ledger.set_asset_price_ex("vaal_orb", 2.0);
        ledger.seed_wallet_balances(vec![(
            "vaal_orb".into(),
            "Vaal Orb".into(),
            100.0,
        )]);

        // Board initialized empty
        ledger.apply_frame(&make_frame(false, vec![]), 1000);

        // Place Listed order: Buy 10 Annul for 60 Vaal
        let listed = ObservedSlot {
            slot_index: 0,
            status: SlotStatus::Listed,
            want_asset: Some("orb_of_annulment".into()),
            have_asset: Some("vaal_orb".into()),
            want_icon_hash: None,
            have_icon_hash: None,
            buying_desaturated: true,
            selling_desaturated: false,
            want_total: Some(10),
            have_total: Some(60),
            received_qty: Some(0),
            leftover_qty: Some(60),
            raw_ocr: None,
        };
        ledger.apply_frame(&make_frame(false, vec![listed.clone()]), 2000);
        assert_eq!(ledger.balance_of("vaal_orb").unwrap().free_qty, 40.0);
        assert_eq!(ledger.balance_of("vaal_orb").unwrap().locked_qty, 60.0);

        // Wave 1 fills 4 Annul (spending 24 Vaal -> 36 leftover)
        let mut wave1 = listed.clone();
        wave1.buying_desaturated = false;
        wave1.received_qty = Some(4);
        wave1.leftover_qty = Some(36);
        ledger.apply_frame(&make_frame(false, vec![wave1]), 3000);

        // User claims wave 1 (4 -> 0 while order remains active with 36 leftover)
        let mut after_claim1 = listed.clone();
        after_claim1.buying_desaturated = true;
        after_claim1.received_qty = Some(0);
        after_claim1.leftover_qty = Some(36);
        let d1 = ledger.apply_frame(&make_frame(false, vec![after_claim1]), 4000);
        assert_eq!(d1.partial_claims, 1);
        assert_eq!(ledger.balance_of("orb_of_annulment").unwrap().free_qty, 4.0);
        assert_eq!(ledger.balance_of("vaal_orb").unwrap().locked_qty, 36.0);

        // Wave 2 fills remaining 6 Annul (spending 36 Vaal -> 0 leftover)
        let mut wave2 = listed.clone();
        wave2.status = SlotStatus::Completed;
        wave2.buying_desaturated = false;
        wave2.selling_desaturated = true;
        wave2.received_qty = Some(6);
        wave2.leftover_qty = Some(0);
        ledger.apply_frame(&make_frame(false, vec![wave2]), 5000);

        // User claims final wave (slot disappears)
        let d2 = ledger.apply_frame(&make_frame(false, vec![]), 6000);
        assert_eq!(d2.claimed_orders, 1);
        assert_eq!(ledger.balance_of("orb_of_annulment").unwrap().free_qty, 10.0);
        assert_eq!(ledger.balance_of("vaal_orb").unwrap().locked_qty, 0.0);
        assert_eq!(ledger.balance_of("vaal_orb").unwrap().free_qty, 40.0);
        // Double-entry cost basis carried cleanly: 60 Vaal * 2 Ex = 120 Ex / 10 Annul = 12 Ex avg cost!
        assert!((ledger.balance_of("orb_of_annulment").unwrap().avg_cost_ex - 12.0).abs() < 1e-6);
    }
}
