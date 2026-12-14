use crate::capture::{capture_region_rgb, is_image_mostly_black};
use crate::config::ScreenRect;
use crate::ocr::{clean_currency_label, OcrEngine};
use image::RgbImage;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use std::sync::OnceLock;

const MAX_LOG_ENTRIES: usize = 120;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrackedOrderSlot {
    pub slot_index: usize,
    pub status: String, // "EMPTY" | "LISTED" | "COMPLETED"
    pub want_name: String,
    pub have_name: String,
    pub want_total: u32,
    pub have_total: u32,
    pub received_qty: u32,
    pub leftover_qty: u32,
    pub actual_spent: u32,
    pub is_partial: bool,
    pub settled: bool,
    pub raw_ocr: String,
}

impl TrackedOrderSlot {
    pub fn empty(slot_index: usize) -> Self {
        Self {
            slot_index,
            status: "EMPTY".to_string(),
            want_name: String::new(),
            have_name: String::new(),
            want_total: 0,
            have_total: 0,
            received_qty: 0,
            leftover_qty: 0,
            actual_spent: 0,
            is_partial: false,
            settled: false,
            raw_ocr: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InventoryHolding {
    pub item_name: String,
    pub quote_currency: String,
    pub units: f64,
    pub avg_unit_cost: f64,
    pub total_cost: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionLogEntry {
    pub timestamp_ms: u64,
    pub kind: String,
    pub message: String,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AltSessionContext {
    pub mode: String, // "BUY" | "EXIT" | "QUEUE_CHECK"
    pub effective_budget: f64,
    pub budget_currency: String,
    pub held_units: f64,
    pub avg_unit_cost: f64,
    pub headline: String,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SessionStateSnapshot {
    pub awake: bool,
    pub bankroll_currency: String,
    pub starting_bankroll: f64,
    pub available_budget: f64,
    pub locked_capital: f64,
    pub inventory_cost: f64,
    pub realized_profit: f64,
    pub current_want: String,
    pub current_have: String,
    pub current_want_qty: u32,
    pub current_have_qty: u32,
    pub slot_count_text: String,
    pub slots: Vec<TrackedOrderSlot>,
    pub inventory: Vec<InventoryHolding>,
    pub last_alt_context: Option<AltSessionContext>,
    pub logs: Vec<SessionLogEntry>,
}

impl Default for SessionStateSnapshot {
    fn default() -> Self {
        Self {
            awake: false,
            bankroll_currency: "exalt".to_string(),
            starting_bankroll: 200.0,
            available_budget: 200.0,
            locked_capital: 0.0,
            inventory_cost: 0.0,
            realized_profit: 0.0,
            current_want: String::new(),
            current_have: String::new(),
            current_want_qty: 0,
            current_have_qty: 0,
            slot_count_text: "0/10".to_string(),
            slots: (0..10).map(TrackedOrderSlot::empty).collect(),
            inventory: Vec::new(),
            last_alt_context: None,
            logs: Vec::new(),
        }
    }
}

pub fn canonical_anchor(name: &str) -> Option<&'static str> {
    let low = name.trim().to_ascii_lowercase();
    if low.is_empty() {
        return None;
    }
    if low.contains("divine") || low == "div" || low == "d" {
        return Some("divine");
    }
    if low.contains("chaos") || low == "c" {
        return Some("chaos");
    }
    if low.contains("exalt") || low == "ex" {
        return Some("exalt");
    }
    None
}

pub fn anchor_display(anchor: &str) -> &'static str {
    match anchor {
        "divine" => "Divine Orb",
        "chaos" => "Chaos Orb",
        _ => "Exalted Orb",
    }
}

pub fn sub_rect(base: &ScreenRect, rx: f64, ry: f64, rw: f64, rh: f64) -> ScreenRect {
    ScreenRect {
        x: base.x + ((base.w as f64) * rx).round() as i32,
        y: base.y + ((base.h as f64) * ry).round() as i32,
        w: ((base.w as f64) * rw).round().max(8.0) as i32,
        h: ((base.h as f64) * rh).round().max(8.0) as i32,
    }
}

pub fn header_rect(ex: &ScreenRect) -> ScreenRect {
    sub_rect(ex, 0.24, 0.0, 0.52, 0.08)
}

pub fn top_want_name_rect(ex: &ScreenRect) -> ScreenRect {
    sub_rect(ex, 0.08, 0.118, 0.235, 0.062)
}

pub fn top_want_qty_rect(ex: &ScreenRect) -> ScreenRect {
    sub_rect(ex, 0.325, 0.122, 0.11, 0.052)
}

pub fn top_have_qty_rect(ex: &ScreenRect) -> ScreenRect {
    sub_rect(ex, 0.565, 0.122, 0.11, 0.052)
}

pub fn top_have_name_rect(ex: &ScreenRect) -> ScreenRect {
    sub_rect(ex, 0.72, 0.118, 0.235, 0.062)
}

pub fn slot_counter_rect(ex: &ScreenRect) -> ScreenRect {
    sub_rect(ex, 0.90, 0.235, 0.075, 0.045)
}

pub fn slot_cell_rect(ex: &ScreenRect, idx: usize) -> ScreenRect {
    let col = idx % 2;
    let row = idx / 2;
    let rx = if col == 0 { 0.025 } else { 0.495 };
    let ry = 0.30 + (row as f64) * 0.132;
    sub_rect(ex, rx, ry, 0.46, 0.124)
}

pub fn slot_buying_qty_rect(cell: &ScreenRect) -> ScreenRect {
    sub_rect(cell, 0.01, 0.18, 0.15, 0.36)
}

pub fn slot_center_rect(cell: &ScreenRect) -> ScreenRect {
    sub_rect(cell, 0.20, 0.20, 0.58, 0.56)
}

pub fn slot_selling_qty_rect(cell: &ScreenRect) -> ScreenRect {
    sub_rect(cell, 0.78, 0.18, 0.15, 0.36)
}

pub fn slot_status_rect(cell: &ScreenRect) -> ScreenRect {
    sub_rect(cell, 0.10, 0.76, 0.78, 0.22)
}

pub fn is_exchange_header_text(raw: &str) -> bool {
    let low = raw.trim().to_ascii_lowercase();
    (low.contains("currency") && (low.contains("exch") || low.contains("xchan")))
        || low.contains("currency exchange")
}

pub fn parse_slot_counter(raw: &str) -> Option<(u32, u32)> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"(\d{1,2})\s*/\s*(\d{1,2})").unwrap());
    let caps = re.captures(raw)?;
    let a = caps.get(1)?.as_str().parse::<u32>().ok()?;
    let b = caps.get(2)?.as_str().parse::<u32>().ok()?;
    if b > 0 && a <= b {
        Some((a, b))
    } else {
        None
    }
}

pub fn extract_first_int(raw: &str) -> Option<u32> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"\d[\d,]*").unwrap());
    let m = re.find(raw)?;
    let clean = m.as_str().replace(',', "");
    clean.parse::<u32>().ok()
}

pub fn extract_pair_ints(raw: &str) -> Option<(u32, u32)> {
    static RATIO_RE: OnceLock<Regex> = OnceLock::new();
    static NUM_RE: OnceLock<Regex> = OnceLock::new();
    // Strip explicit ratio expressions like "1 : 1.86" or "1 : 2.18" first
    let ratio_re = RATIO_RE.get_or_init(|| Regex::new(r"\d+\s*:\s*\d+(?:\.\d+)?").unwrap());
    let num_re = NUM_RE.get_or_init(|| Regex::new(r"\d[\d,]*").unwrap());
    let stripped = ratio_re.replace_all(raw, " ");
    let mut vals = Vec::new();
    for m in num_re.find_iter(&stripped) {
        let clean = m.as_str().replace(',', "");
        if let Ok(v) = clean.parse::<u32>() {
            if v > 0 {
                vals.push(v);
            }
        }
    }
    if vals.len() >= 2 {
        Some((vals[0], vals[1]))
    } else {
        None
    }
}

pub fn parse_slot_status(raw: &str) -> &'static str {
    let low = raw.trim().to_ascii_lowercase();
    if low.contains("complet") || low.contains("omplet") {
        "COMPLETED"
    } else if low.contains("list") || low.contains("order listed") {
        "LISTED"
    } else {
        "EMPTY"
    }
}

fn fast_image_hash(img: &RgbImage) -> u64 {
    let raw = img.as_raw();
    let mut h: u64 = 0xcbf29ce484222325;
    let step = (raw.len() / 256).max(3);
    for &b in raw.iter().step_by(step) {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h ^ ((img.width() as u64) << 32) ^ (img.height() as u64)
}

fn session_file_path() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::current_dir().ok())
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("hideout-warrior").join("session_state.json")
}

pub struct SessionManager {
    pub state: SessionStateSnapshot,
    header_hash: Option<u64>,
    top_hash: Option<u64>,
    counter_hash: Option<u64>,
    slot_hashes: [Option<u64>; 10],
}

impl SessionManager {
    pub fn load_or_default() -> Self {
        let state = fs::read_to_string(session_file_path())
            .ok()
            .and_then(|s| serde_json::from_str::<SessionStateSnapshot>(&s).ok())
            .map(|mut st| {
                st.awake = false;
                while st.slots.len() < 10 {
                    st.slots.push(TrackedOrderSlot::empty(st.slots.len()));
                }
                st.slots.truncate(10);
                st
            })
            .unwrap_or_default();

        Self {
            state,
            header_hash: None,
            top_hash: None,
            counter_hash: None,
            slot_hashes: [None; 10],
        }
    }

    pub fn save_persisted(&self) {
        let path = session_file_path();
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(&self.state) {
            let _ = fs::write(path, json);
        }
    }

    pub fn push_log(&mut self, now_ms: u64, kind: &str, message: String, detail: String) {
        self.state.logs.insert(
            0,
            SessionLogEntry {
                timestamp_ms: now_ms,
                kind: kind.to_string(),
                message,
                detail,
            },
        );
        self.state.logs.truncate(MAX_LOG_ENTRIES);
    }

    pub fn reset(&mut self, starting_bankroll: f64, currency: String, now_ms: u64) {
        let cur = canonical_anchor(&currency).unwrap_or("exalt").to_string();
        let start = starting_bankroll.max(0.0);
        self.state = SessionStateSnapshot {
            awake: self.state.awake,
            bankroll_currency: cur.clone(),
            starting_bankroll: start,
            available_budget: start,
            locked_capital: 0.0,
            inventory_cost: 0.0,
            realized_profit: 0.0,
            current_want: self.state.current_want.clone(),
            current_have: self.state.current_have.clone(),
            current_want_qty: self.state.current_want_qty,
            current_have_qty: self.state.current_have_qty,
            slot_count_text: self.state.slot_count_text.clone(),
            slots: (0..10).map(TrackedOrderSlot::empty).collect(),
            inventory: Vec::new(),
            last_alt_context: None,
            logs: Vec::new(),
        };
        self.header_hash = None;
        self.top_hash = None;
        self.counter_hash = None;
        self.slot_hashes = [None; 10];
        self.push_log(
            now_ms,
            "RESET",
            format!("Session started with {start:.1} {}", anchor_display(&cur)),
            String::new(),
        );
        self.save_persisted();
    }

    pub fn sync_free_budget(&mut self, free_budget: f64, now_ms: u64) {
        let clamped = free_budget.max(0.0);
        self.state.starting_bankroll =
            clamped + self.state.locked_capital + self.state.inventory_cost - self.state.realized_profit;
        self.state.available_budget = clamped;
        self.push_log(
            now_ms,
            "BUDGET_SYNC",
            format!(
                "Synced Available Budget to {clamped:.1} {}",
                anchor_display(&self.state.bankroll_currency)
            ),
            format!(
                "Locked={:.1} Inventory={:.1} P&L={:+.1}",
                self.state.locked_capital, self.state.inventory_cost, self.state.realized_profit
            ),
        );
        self.save_persisted();
    }

    pub fn tag_slot(
        &mut self,
        slot_index: usize,
        want_name: String,
        have_name: String,
        now_ms: u64,
    ) -> Result<(), String> {
        if slot_index >= 10 {
            return Err("Slot index out of range".into());
        }
        let clean_want = clean_currency_label(&want_name);
        let clean_have = clean_currency_label(&have_name);
        {
            let slot = &mut self.state.slots[slot_index];
            slot.want_name = clean_want.clone();
            slot.have_name = clean_have.clone();
        }
        self.push_log(
            now_ms,
            "SLOT_TAG",
            format!("Slot #{} tagged: {} <- {}", slot_index + 1, clean_want, clean_have),
            String::new(),
        );
        self.recompute_ledger();
        self.save_persisted();
        Ok(())
    }

    pub fn clear_logs(&mut self) {
        self.state.logs.clear();
        self.save_persisted();
    }

    pub fn clear_hashes(&mut self) {
        self.header_hash = None;
        self.top_hash = None;
        self.counter_hash = None;
        self.header_hash = None;
        self.top_hash = None;
        self.counter_hash = None;
        self.slot_hashes = [None; 10];
    }

    fn recompute_ledger(&mut self) {
        let cur = canonical_anchor(&self.state.bankroll_currency).unwrap_or("exalt");
        let mut locked = 0.0;
        for slot in &self.state.slots {
            if slot.status == "LISTED"
                && canonical_anchor(&slot.have_name) == Some(cur)
                && slot.have_total > 0
            {
                locked += slot.have_total as f64;
            }
        }
        let inv_cost: f64 = self
            .state
            .inventory
            .iter()
            .filter(|i| canonical_anchor(&i.quote_currency) == Some(cur))
            .map(|i| i.total_cost)
            .sum();

        self.state.locked_capital = locked;
        self.state.inventory_cost = inv_cost;
        self.state.available_budget = (self.state.starting_bankroll
            + self.state.realized_profit
            - locked
            - inv_cost)
            .max(0.0);
    }

    fn apply_slot_settlement(&mut self, slot_idx: usize, now_ms: u64) {
        let cur = canonical_anchor(&self.state.bankroll_currency)
            .unwrap_or("exalt")
            .to_string();
        let (want_name, have_name, want_total, have_total, received_qty, leftover_qty, raw_ocr) = {
            let s = &mut self.state.slots[slot_idx];
            if s.settled {
                return;
            }
            s.settled = true;
            s.actual_spent = s.have_total.saturating_sub(s.leftover_qty);
            s.is_partial = s.received_qty > 0 && s.leftover_qty > 0;
            (
                s.want_name.clone(),
                s.have_name.clone(),
                s.want_total,
                s.have_total,
                s.received_qty,
                s.leftover_qty,
                s.raw_ocr.clone(),
            )
        };

        let is_partial = received_qty > 0 && leftover_qty > 0;
        let actual_spent = have_total.saturating_sub(leftover_qty);

        if is_partial {
            self.push_log(
                now_ms,
                "PARTIAL_FILL",
                format!(
                    "Slot #{} partial: +{} {} (spent {}, refunded {})",
                    slot_idx + 1,
                    received_qty,
                    if want_name.is_empty() { "item" } else { &want_name },
                    actual_spent,
                    leftover_qty
                ),
                raw_ocr.clone(),
            );
        } else {
            self.push_log(
                now_ms,
                "ORDER_COMPLETED",
                format!(
                    "Slot #{} completed: +{} {} (spent {})",
                    slot_idx + 1,
                    received_qty,
                    if want_name.is_empty() { "item" } else { &want_name },
                    actual_spent
                ),
                raw_ocr.clone(),
            );
        }

        if received_qty == 0 {
            self.recompute_ledger();
            return;
        }

        let spent_f = actual_spent as f64;
        let rec_f = received_qty as f64;

        // Buying an item using our bankroll currency -> add to held inventory
        if canonical_anchor(&have_name) == Some(cur.as_str())
            && !want_name.is_empty()
            && canonical_anchor(&want_name) != Some(cur.as_str())
            && spent_f > 0.0
        {
            if let Some(pos) = self
                .state
                .inventory
                .iter()
                .position(|h| h.item_name.eq_ignore_ascii_case(&want_name))
            {
                let h = &mut self.state.inventory[pos];
                h.units += rec_f;
                h.total_cost += spent_f;
                h.avg_unit_cost = if h.units > 0.0 { h.total_cost / h.units } else { 0.0 };
            } else {
                self.state.inventory.push(InventoryHolding {
                    item_name: want_name.clone(),
                    quote_currency: cur.clone(),
                    units: rec_f,
                    avg_unit_cost: spent_f / rec_f,
                    total_cost: spent_f,
                });
            }
        }
        // Selling a held item back into our bankroll currency -> realize profit & compound!
        else if canonical_anchor(&want_name) == Some(cur.as_str())
            && !have_name.is_empty()
            && canonical_anchor(&have_name) != Some(cur.as_str())
        {
            let sold_units = spent_f.max(if actual_spent == 0 { have_total as f64 } else { 0.0 });
            if let Some(pos) = self
                .state
                .inventory
                .iter()
                .position(|h| h.item_name.eq_ignore_ascii_case(&have_name))
            {
                let cost_basis = {
                    let h = &mut self.state.inventory[pos];
                    let matched = sold_units.min(h.units);
                    let cost = matched * h.avg_unit_cost;
                    h.units = (h.units - matched).max(0.0);
                    h.total_cost = (h.total_cost - cost).max(0.0);
                    cost
                };
                self.state.inventory.retain(|h| h.units > 0.001);
                let pnl = rec_f - cost_basis;
                self.state.realized_profit += pnl;
                self.push_log(
                    now_ms,
                    "PROFIT",
                    format!(
                        "Realized {:+.1} {} selling {} {} (revenue {:.0} - cost {:.1})",
                        pnl,
                        anchor_display(&cur),
                        sold_units,
                        have_name,
                        rec_f,
                        cost_basis
                    ),
                    format!("Order {} <-> {}", want_total, have_total),
                );
            }
        }

        self.recompute_ledger();
    }

    pub fn apply_observed_slot(
        &mut self,
        idx: usize,
        status: &str,
        want_total: u32,
        have_total: u32,
        received_qty: u32,
        leftover_qty: u32,
        raw_ocr: String,
        now_ms: u64,
    ) -> bool {
        if idx >= 10 {
            return false;
        }
        let prev_status = self.state.slots[idx].status.clone();
        let prev_rec = self.state.slots[idx].received_qty;
        let prev_left = self.state.slots[idx].leftover_qty;

        if status == "EMPTY" {
            if prev_status != "EMPTY" {
                self.state.slots[idx] = TrackedOrderSlot::empty(idx);
                self.push_log(
                    now_ms,
                    "SLOT_CLEARED",
                    format!("Slot #{} cleared / claimed", idx + 1),
                    raw_ocr,
                );
                self.recompute_ledger();
                return true;
            }
            return false;
        }

        // Bind currency pair from top bar if moving from EMPTY -> active or still unbound
        let cur_want = self.state.current_want.clone();
        let cur_have = self.state.current_have.clone();
        let needs_bind = prev_status == "EMPTY"
            || (self.state.slots[idx].want_name.is_empty() && !cur_want.is_empty());

        let mut bound_now = false;
        {
            let s = &mut self.state.slots[idx];
            s.status = status.to_string();
            if want_total > 0 {
                s.want_total = want_total;
            }
            if have_total > 0 {
                s.have_total = have_total;
            }
            s.received_qty = received_qty;
            s.leftover_qty = leftover_qty;
            s.actual_spent = s.have_total.saturating_sub(s.leftover_qty);
            s.is_partial = s.received_qty > 0 && s.leftover_qty > 0;
            s.raw_ocr = raw_ocr.clone();
            if needs_bind && (!cur_want.is_empty() || !cur_have.is_empty()) {
                s.want_name = cur_want.clone();
                s.have_name = cur_have.clone();
                bound_now = true;
            }
        }

        if bound_now {
            self.push_log(
                now_ms,
                "SLOT_BOUND",
                format!(
                    "Slot #{} bound: {} <- {} ({} <-> {})",
                    idx + 1,
                    self.state.slots[idx].want_name,
                    self.state.slots[idx].have_name,
                    self.state.slots[idx].want_total,
                    self.state.slots[idx].have_total
                ),
                raw_ocr,
            );
        }

        if status == "COMPLETED" && !self.state.slots[idx].settled {
            self.apply_slot_settlement(idx, now_ms);
        } else {
            self.recompute_ledger();
        }

        prev_status != status || prev_rec != received_qty || prev_left != leftover_qty || bound_now
    }

    pub fn evaluate_alt_context(
        &mut self,
        want_name: &str,
        have_name: &str,
        now_ms: u64,
    ) -> AltSessionContext {
        let w = clean_currency_label(want_name);
        let h = clean_currency_label(have_name);
        let cur = canonical_anchor(&self.state.bankroll_currency)
            .unwrap_or("exalt")
            .to_string();

        // Case B: Reselling an item currently held in inventory -> EXIT MODE
        if let Some(holding) = self
            .state
            .inventory
            .iter()
            .find(|it| !h.is_empty() && it.item_name.eq_ignore_ascii_case(&h) && it.units > 0.0)
        {
            let ctx = AltSessionContext {
                mode: "EXIT".to_string(),
                effective_budget: holding.total_cost,
                budget_currency: cur.clone(),
                held_units: holding.units,
                avg_unit_cost: holding.avg_unit_cost,
                headline: format!(
                    "EXIT MODE: {:.0}u {} held @ {:.2} {}/u",
                    holding.units,
                    holding.item_name,
                    holding.avg_unit_cost,
                    anchor_display(&cur)
                ),
                detail: "Partial/full fill cost basis loaded — compare live Ask against your cost.".into(),
            };
            self.state.last_alt_context = Some(ctx.clone());
            self.push_log(now_ms, "ALT_CONTEXT", ctx.headline.clone(), ctx.detail.clone());
            return ctx;
        }

        // Case C: Hovering Alt over a pair that already has an open LISTED order -> QUEUE CHECK
        if let Some(slot) = self.state.slots.iter().find(|s| {
            s.status == "LISTED"
                && !w.is_empty()
                && !h.is_empty()
                && s.want_name.eq_ignore_ascii_case(&w)
                && s.have_name.eq_ignore_ascii_case(&h)
        }) {
            let ratio = if slot.want_total > 0 {
                slot.have_total as f64 / slot.want_total as f64
            } else {
                0.0
            };
            let ctx = AltSessionContext {
                mode: "QUEUE_CHECK".to_string(),
                effective_budget: self.state.available_budget,
                budget_currency: cur.clone(),
                held_units: 0.0,
                avg_unit_cost: ratio,
                headline: format!(
                    "QUEUE CHECK (Slot #{}): Open {} <-> {} ({:.2} rate)",
                    slot.slot_index + 1,
                    slot.want_total,
                    slot.have_total,
                    ratio
                ),
                detail: "Check if your open order is still competitive vs top competing tier.".into(),
            };
            self.state.last_alt_context = Some(ctx.clone());
            self.push_log(now_ms, "ALT_CONTEXT", ctx.headline.clone(), ctx.detail.clone());
            return ctx;
        }

        // Case A: Starting a new flip -> BUY MODE using Available Free Budget
        let ctx = AltSessionContext {
            mode: "BUY".to_string(),
            effective_budget: self.state.available_budget,
            budget_currency: cur.clone(),
            held_units: 0.0,
            avg_unit_cost: 0.0,
            headline: format!(
                "BUY MODE: {:.1} {} Free Budget",
                self.state.available_budget,
                anchor_display(&cur)
            ),
            detail: format!(
                "Locked: {:.1} | Inventory: {:.1} | P&L: {:+.1}",
                self.state.locked_capital, self.state.inventory_cost, self.state.realized_profit
            ),
        };
        self.state.last_alt_context = Some(ctx.clone());
        ctx
    }

    /// Tick the full Currency Exchange watcher. Returns true if state changed.
    pub fn tick_exchange_window(
        &mut self,
        eng: &mut OcrEngine,
        ex_box: &ScreenRect,
        now_ms: u64,
    ) -> bool {
        if !ex_box.is_valid() {
            return false;
        }
        let mut changed = false;

        // Stage A: Wake/sleep header detection (pixel-hash gated)
        let hdr = header_rect(ex_box);
        if let Ok(hdr_rgb) = capture_region_rgb(&hdr) {
            let h = fast_image_hash(&hdr_rgb);
            if self.header_hash != Some(h) {
                self.header_hash = Some(h);
                let text = eng
                    .scan_rgb(&hdr_rgb, 1.5)
                    .map(|bs| bs.into_iter().map(|b| b.text).collect::<Vec<_>>().join(" "))
                    .unwrap_or_default();
                let next_awake = is_exchange_header_text(&text);
                if next_awake != self.state.awake {
                    self.state.awake = next_awake;
                    changed = true;
                    if next_awake {
                        self.push_log(
                            now_ms,
                            "WAKE",
                            "Currency Exchange window detected — Session watcher active".into(),
                            text,
                        );
                    } else {
                        self.push_log(
                            now_ms,
                            "SLEEP",
                            "Currency Exchange closed — Session watcher sleeping".into(),
                            text,
                        );
                    }
                } else if !next_awake && !self.state.awake {
                    let trimmed = text.trim().to_string();
                    let already_logged = self
                        .state
                        .logs
                        .first()
                        .map(|l| l.kind == "WAKE_MISS" && l.detail == trimmed)
                        .unwrap_or(false);
                    if !already_logged {
                        let msg = if is_image_mostly_black(&hdr_rgb) {
                            "Header crop is black — switch PoE 2 to Windowed Fullscreen".to_string()
                        } else if trimmed.is_empty() {
                            "Header crop had no readable text — check Exchange Window top edge".to_string()
                        } else {
                            "Header crop did not match 'Currency Exchange'".to_string()
                        };
                        self.push_log(now_ms, "WAKE_MISS", msg, trimmed);
                        changed = true;
                    }
                }
            }
        }

        if !self.state.awake {
            if changed {
                self.save_persisted();
            }
            return changed;
        }

        // Stage B1: Top Want / Have bar (pixel-hash gated combined strip)
        let top_strip = sub_rect(ex_box, 0.06, 0.11, 0.90, 0.08);
        if let Ok(top_rgb) = capture_region_rgb(&top_strip) {
            let h = fast_image_hash(&top_rgb);
            if self.top_hash != Some(h) {
                self.top_hash = Some(h);
                if let Ok(im) = capture_region_rgb(&top_want_name_rect(ex_box)) {
                    if let Ok(bs) = eng.scan_rgb(&im, 1.5) {
                        let raw = bs.into_iter().map(|b| b.text).collect::<Vec<_>>().join(" ");
                        let clean = clean_currency_label(&raw);
                        if !clean.is_empty() && !clean.to_ascii_lowercase().contains("click to select") {
                            self.state.current_want = clean;
                            changed = true;
                        }
                    }
                }
                if let Ok(im) = capture_region_rgb(&top_have_name_rect(ex_box)) {
                    if let Ok(bs) = eng.scan_rgb(&im, 1.5) {
                        let raw = bs.into_iter().map(|b| b.text).collect::<Vec<_>>().join(" ");
                        let clean = clean_currency_label(&raw);
                        if !clean.is_empty() && !clean.to_ascii_lowercase().contains("click to select") {
                            self.state.current_have = clean;
                            changed = true;
                        }
                    }
                }
                if let Ok(im) = capture_region_rgb(&top_want_qty_rect(ex_box)) {
                    if let Ok(bs) = eng.scan_rgb(&im, 1.5) {
                        let raw = bs.into_iter().map(|b| b.text).collect::<Vec<_>>().join(" ");
                        if let Some(q) = extract_first_int(&raw) {
                            self.state.current_want_qty = q;
                        }
                    }
                }
                if let Ok(im) = capture_region_rgb(&top_have_qty_rect(ex_box)) {
                    if let Ok(bs) = eng.scan_rgb(&im, 1.5) {
                        let raw = bs.into_iter().map(|b| b.text).collect::<Vec<_>>().join(" ");
                        if let Some(q) = extract_first_int(&raw) {
                            self.state.current_have_qty = q;
                        }
                    }
                }
            }
        }

        // Stage B2: Slot counter (0/10 .. 10/10)
        if let Ok(cnt_rgb) = capture_region_rgb(&slot_counter_rect(ex_box)) {
            let h = fast_image_hash(&cnt_rgb);
            if self.counter_hash != Some(h) {
                self.counter_hash = Some(h);
                if let Ok(bs) = eng.scan_rgb(&cnt_rgb, 1.6) {
                    let raw = bs.into_iter().map(|b| b.text).collect::<Vec<_>>().join(" ");
                    if let Some((used, cap)) = parse_slot_counter(&raw) {
                        self.state.slot_count_text = format!("{used}/{cap}");
                        changed = true;
                    }
                }
            }
        }

        // Stage B3: 2x5 Order Slots grid (each cell pixel-hash gated independently)
        for idx in 0..10 {
            let cell = slot_cell_rect(ex_box, idx);
            let Ok(cell_rgb) = capture_region_rgb(&cell) else {
                continue;
            };
            let h = fast_image_hash(&cell_rgb);
            if self.slot_hashes[idx] == Some(h) {
                continue;
            }
            self.slot_hashes[idx] = Some(h);

            let status_txt = capture_region_rgb(&slot_status_rect(&cell))
                .ok()
                .and_then(|im| eng.scan_rgb(&im, 1.5).ok())
                .map(|bs| bs.into_iter().map(|b| b.text).collect::<Vec<_>>().join(" "))
                .unwrap_or_default();
            let status = parse_slot_status(&status_txt);

            if status == "EMPTY" {
                if self.apply_observed_slot(idx, "EMPTY", 0, 0, 0, 0, status_txt, now_ms) {
                    changed = true;
                }
                continue;
            }

            let buying_txt = capture_region_rgb(&slot_buying_qty_rect(&cell))
                .ok()
                .and_then(|im| eng.scan_rgb(&im, 1.6).ok())
                .map(|bs| bs.into_iter().map(|b| b.text).collect::<Vec<_>>().join(" "))
                .unwrap_or_default();
            let center_txt = capture_region_rgb(&slot_center_rect(&cell))
                .ok()
                .and_then(|im| eng.scan_rgb(&im, 1.5).ok())
                .map(|bs| bs.into_iter().map(|b| b.text).collect::<Vec<_>>().join(" "))
                .unwrap_or_default();
            let selling_txt = capture_region_rgb(&slot_selling_qty_rect(&cell))
                .ok()
                .and_then(|im| eng.scan_rgb(&im, 1.6).ok())
                .map(|bs| bs.into_iter().map(|b| b.text).collect::<Vec<_>>().join(" "))
                .unwrap_or_default();

            let received_qty = extract_first_int(&buying_txt).unwrap_or(0);
            let leftover_qty = extract_first_int(&selling_txt).unwrap_or(0);
            let (want_total, have_total) = extract_pair_ints(&center_txt).unwrap_or((0, 0));
            let raw_ocr = format!(
                "st=[{status_txt}] buy=[{buying_txt}] ctr=[{center_txt}] sell=[{selling_txt}]"
            );

            if self.apply_observed_slot(
                idx,
                status,
                want_total,
                have_total,
                received_qty,
                leftover_qty,
                raw_ocr,
                now_ms,
            ) {
                changed = true;
            }
        }

        if changed {
            self.save_persisted();
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_pure_parsers_match_poe2_exchange_text() {
        assert!(is_exchange_header_text("CURRENCY EXCHANGE"));
        assert!(is_exchange_header_text("Currency Exchange"));
        assert!(!is_exchange_header_text("PASSIVE SKILL TREE"));

        assert_eq!(parse_slot_counter("10/10"), Some((10, 10)));
        assert_eq!(parse_slot_counter("0 / 10"), Some((0, 10)));
        assert_eq!(parse_slot_status("ORDER COMPLETED"), "COMPLETED");
        assert_eq!(parse_slot_status("ORDER LISTED"), "LISTED");
        assert_eq!(parse_slot_status(""), "EMPTY");

        assert_eq!(extract_first_int("279"), Some(279));
        assert_eq!(extract_first_int("1,250"), Some(1250));
        assert_eq!(
            extract_pair_ints("160 -> 297 1 : 1.86 1 : 1.80"),
            Some((160, 297))
        );
    }

    #[test]
    fn test_partial_fill_and_compounding_profit() {
        let mut mgr = SessionManager {
            state: SessionStateSnapshot::default(),
            header_hash: None,
            top_hash: None,
            counter_hash: None,
            slot_hashes: [None; 10],
        };
        mgr.state.bankroll_currency = "exalt".into();
        mgr.state.starting_bankroll = 300.0;
        mgr.state.available_budget = 300.0;
        mgr.state.current_want = "Simulacrum Splinter".into();
        mgr.state.current_have = "Exalted Orb".into();

        // Listed 160 Splinters for 297 Ex -> 297 Ex locked, 3 Ex free
        mgr.apply_observed_slot(0, "LISTED", 160, 297, 0, 0, "listed".into(), 1000);
        assert!((mgr.state.locked_capital - 297.0).abs() < 1e-6);
        assert!((mgr.state.available_budget - 3.0).abs() < 1e-6);

        // CE2-style partial completion: 10 received, 279 refunded (actual spent = 18 Ex)
        mgr.apply_observed_slot(0, "COMPLETED", 160, 297, 10, 279, "partial".into(), 2000);
        assert!(mgr.state.slots[0].is_partial);
        assert_eq!(mgr.state.slots[0].actual_spent, 18);
        assert!((mgr.state.locked_capital - 0.0).abs() < 1e-6);
        assert!((mgr.state.inventory_cost - 18.0).abs() < 1e-6);
        // Free budget = 300 - 18 = 282 Ex (279 refunded + 3 original free)
        assert!((mgr.state.available_budget - 282.0).abs() < 1e-6);

        // Hover Alt to sell Splinters -> EXIT MODE shows 10u held @ 1.80 Ex/u
        let exit_ctx = mgr.evaluate_alt_context("Exalted Orb", "Simulacrum Splinter", 2500);
        assert_eq!(exit_ctx.mode, "EXIT");
        assert!((exit_ctx.held_units - 10.0).abs() < 1e-6);
        assert!((exit_ctx.avg_unit_cost - 1.8).abs() < 1e-6);

        // Clear slot 0, then sell those 10 Splinters for 24 Ex -> +6 Ex realized profit!
        mgr.apply_observed_slot(0, "EMPTY", 0, 0, 0, 0, String::new(), 3000);
        mgr.state.current_want = "Exalted Orb".into();
        mgr.state.current_have = "Simulacrum Splinter".into();
        mgr.apply_observed_slot(1, "COMPLETED", 24, 10, 24, 0, "sold".into(), 4000);

        assert!((mgr.state.realized_profit - 6.0).abs() < 1e-6);
        assert!((mgr.state.inventory_cost - 0.0).abs() < 1e-6);
        // Free budget compounded to 306 Ex!
        assert!((mgr.state.available_budget - 306.0).abs() < 1e-6);
    }
}
