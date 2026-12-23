use crate::ocr_onnx::TierPayload;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveOrderBook {
    pub id: String,
    pub timestamp_ms: i64,
    pub want_asset: String,
    pub have_asset: String,
    #[serde(default)]
    pub want_name: Option<String>,
    #[serde(default)]
    pub have_name: Option<String>,
    #[serde(default)]
    pub want_icon_url: Option<String>,
    #[serde(default)]
    pub have_icon_url: Option<String>,
    /// Market ratio in `have_per_want` units (e.g. `108.80` for `1 Divine : 108.80 Exalt`).
    pub market_ratio: f64,
    pub available: Vec<TierPayload>,
    pub competing: Vec<TierPayload>,
    pub is_live: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PathwayLeg {
    pub from_asset: String,
    pub to_asset: String,
    /// `"LIVE"` | `"GGG_1H"` | `"SCOUT"`
    pub source: String,
    pub want_qty: u64,
    pub have_qty: u64,
    /// Effective conversion rate (`to_asset` received per 1 `from_asset` spent).
    pub rate: f64,
    pub gold_cost: u64,
    pub queue_depth: u64,
    pub bait_wall_warning: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FlipPathway {
    pub id: String,
    /// `"TAKER"` | `"MAKER"`
    pub mode: String,
    pub legs: Vec<PathwayLeg>,
    pub input_asset: String,
    pub input_qty: f64,
    pub output_qty: f64,
    pub profit_qty: f64,
    pub roi_pct: f64,
    pub total_gold: u64,
    pub profit_per_10k_gold: f64,
    pub drift_warning: Option<String>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MarketEdge {
    pub from_asset: String,
    pub to_asset: String,
    /// Conversion rate: units of `to_asset` received per 1 unit of `from_asset`.
    pub rate: f64,
    /// `"LIVE"` | `"GGG_1H"` | `"SCOUT"`
    pub source: String,
    /// Maximum safe trade size in `from_asset` units.
    pub liquidity_from: f64,
    /// Estimated Gold fee per unit of `to_asset` received (0 = auto-estimate by asset).
    #[serde(default)]
    pub gold_per_unit_to: u64,
    #[serde(default)]
    pub queue_depth: u64,
    #[serde(default)]
    pub bait_wall: bool,
}

fn norm_asset(s: &str) -> String {
    s.trim()
        .to_ascii_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect::<String>()
        .split('_')
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join("_")
}

/// Estimates PoE 2 Currency Exchange Gold fee for receiving `received_qty` units of `to_asset`.
pub fn estimate_poe2_gold_fee(to_asset: &str, received_qty: u64) -> u64 {
    if received_qty == 0 {
        return 0;
    }
    let cid = norm_asset(to_asset);
    let per_unit: u64 = match cid.as_str() {
        "mirror_of_kalandra" | "mirror" => 2500,
        "hinekora_s_lock" | "hinekoras_lock" => 1200,
        "divine_orb" | "divine" => 800,
        "perfect_jeweller_s_orb" | "perfect_jewellers_orb" => 600,
        "orb_of_annulment" | "fracturing_orb" => 250,
        "exalted_orb" | "exalted" | "exalt" | "ex" => 150,
        "chaos_orb" | "chaos" => 120,
        "vaal_orb" | "regal_orb" | "orb_of_alchemy" | "orb_of_chance" => 80,
        _ if cid.contains("omen") => 300,
        _ if cid.contains("splinter") || cid.contains("shard") => 15,
        _ => 60,
    };
    (per_unit.saturating_mul(received_qty)).max(25)
}

/// Returns `have_per_want = right / left` for a tier (how many `have_asset` per 1 `want_asset`).
fn tier_have_per_want(t: &TierPayload) -> Option<f64> {
    if t.left > 0.0 && t.right > 0.0 && t.left.is_finite() && t.right.is_finite() {
        Some(t.right / t.left)
    } else {
        None
    }
}

/// Sweeps a bridge book's Available tiers with `budget` whole units of the book's `have_asset`.
/// Tails and nonpositive stock are ignored, each tier is capped by its own want stock, and every
/// fill is paid in rounded-up whole Have units without exceeding the remaining budget.
/// Returns `(spent_have, received_want)`. No minimum-reference fallback: partial fills are real.
pub(crate) fn fill_bridge(book: &LiveOrderBook, budget: u64) -> (u64, u64) {
    let mut remaining = budget;
    let mut received = 0u64;
    for tier in book.available.iter().filter(|t| !t.is_tail) {
        if remaining == 0 {
            break;
        }
        if tier.stock <= 0 {
            continue;
        }
        let Some(have_per_want) = tier_have_per_want(tier) else {
            continue;
        };
        let affordable = ((remaining as f64) / have_per_want + 1e-9).floor() as u64;
        let want = affordable.min(tier.stock as u64);
        if want == 0 {
            continue;
        }
        let cost = ((want as f64) * have_per_want).ceil() as u64;
        if cost == 0 || cost > remaining {
            continue;
        }
        remaining -= cost;
        received += want;
    }
    (budget - remaining, received)
}

/// Detects a bait wall on an order-book side: top tier has tiny stock (`1..=3`) while the
/// immediate second tier jumps by `>= 1.5%`.
fn detect_bait_wall(tiers: &[TierPayload]) -> Option<(i64, f64)> {
    let valid: Vec<&TierPayload> = tiers
        .iter()
        .filter(|t| !t.is_tail && tier_have_per_want(t).is_some())
        .collect();
    if valid.len() < 2 {
        return None;
    }
    let t0 = valid[0];
    let t1 = valid[1];
    if t0.stock > 0 && t0.stock <= 3 {
        let r0 = tier_have_per_want(t0)?;
        let r1 = tier_have_per_want(t1)?;
        let jump_pct = ((r1 - r0).abs() / r0.max(1e-9)) * 100.0;
        if jump_pct >= 1.5 {
            return Some((t0.stock, jump_pct));
        }
    }
    None
}

/// Computes exact whole-number `(want_qty, have_qty)` sized cleanly to `max_have` at target
/// `have_per_want` price (how much `have_asset` you pay per 1 `want_asset`).
fn size_whole_order_for_budget(
    have_per_want: f64,
    max_have: u64,
    cap_want: Option<u64>,
) -> (u64, u64) {
    if have_per_want <= 0.0 || !have_per_want.is_finite() || max_have == 0 {
        return (0, 0);
    }

    let raw_want = ((max_have as f64) / have_per_want).floor() as u64;
    let capped_want = match cap_want {
        Some(cap) if cap > 0 => raw_want.min(cap),
        _ => raw_want,
    };

    if capped_want == 0 {
        return (0, 0);
    }

    // Exact whole-number have cost (rounded cleanly, never exceeding max_have)
    let have_needed = ((capped_want as f64) * have_per_want)
        .round()
        .max(1.0)
        .min(max_have as f64) as u64;
    (capped_want, have_needed)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IntegerSpreadSolution {
    pub executable: bool,
    pub units: u64,
    pub buy_quote: u64,
    pub sell_quote: u64,
    pub min_units: u64,
    pub min_buy_quote: u64,
    pub min_sell_quote: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ExecutionStep {
    pub step: u32,
    pub kind: String,
    pub have_name: String,
    pub want_name: String,
    pub have_qty: u64,
    pub want_qty: u64,
    pub rate: f64,
    pub source: String,
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ExecutionPlan {
    pub steps: Vec<ExecutionStep>,
    pub executable: bool,
    pub warning: Option<String>,
    pub start_currency: String,
    pub start_budget_int: u64,
    pub deployed_quote_int: u64,
    pub gross_return_quote_int: u64,
    pub net_profit_quote_int: i64,
    pub net_roi_pct: f64,
    pub whole_units: u64,
    pub budget_utilization_pct: f64,
    pub leftover_quote_int: u64,
    pub total_gold: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RouteLegInput {
    pub have_asset: String,
    pub want_asset: String,
    pub have_name: String,
    pub want_name: String,
    pub effective_ratio: f64,
    pub source: String,
    #[serde(default = "default_fillable_pct")]
    pub fillable_pct: f64,
}

fn default_fillable_pct() -> f64 {
    100.0
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TradePlan {
    pub strategy: String,
    pub strategy_label: String,
    pub item_name: String,
    pub quote_name: String,
    pub reversed_orientation: bool,
    pub buy_section: String,
    pub sell_section: String,
    pub recommended_buy_price: f64,
    pub recommended_sell_price: f64,
    pub spread_quote: f64,
    pub roi_pct: f64,
    pub whole_units: u64,
    pub deployed_quote: f64,
    pub reserve_quote: f64,
    pub gross_return_quote: f64,
    pub budget_profit_quote: f64,
    pub budget_profit_exalt: f64,
    pub budget_profit_divine: f64,
    pub step0_text: Option<String>,
    pub step1_text: String,
    pub step2_text: String,
    pub verdict: String,
    pub verdict_reason: String,
    pub skipped_thin_sell: bool,
    pub total_gold: u64,
    pub min_buy_quote: u64,
    pub min_units: u64,
    pub min_sell_quote: u64,
}

pub(crate) fn same_asset(left: &str, right: &str) -> bool {
    norm_asset(left) == norm_asset(right)
        || canonical_anchor(left).is_some_and(|anchor| canonical_anchor(right) == Some(anchor))
}

fn canonical_anchor(name: &str) -> Option<&'static str> {
    let low = name.trim().to_ascii_lowercase();
    if low.is_empty() {
        return None;
    }
    if low.contains("divine") || low == "div" || low == "d" {
        Some("divine")
    } else if low.contains("chaos") || low == "c" {
        Some("chaos")
    } else if low.contains("exalt") || low == "ex" {
        Some("exalt")
    } else {
        None
    }
}

fn anchor_display(anchor: &str) -> &'static str {
    match anchor {
        "divine" => "Divine Orb",
        "chaos" => "Chaos Orb",
        _ => "Exalted Orb",
    }
}

fn anchor_exalt_value(anchor: &str, div_rate: f64, chaos_rate: f64) -> f64 {
    match anchor {
        "divine" => {
            if div_rate > 0.0 {
                div_rate
            } else {
                150.0
            }
        }
        "chaos" => {
            if chaos_rate > 0.0 {
                chaos_rate
            } else {
                4.0
            }
        }
        _ => 1.0,
    }
}

/// Find the best whole-integer item bundle within `max_quote_int` where `sell > buy`.
pub fn solve_integer_spread(
    buy_price_per_item: f64,
    sell_price_per_item: f64,
    max_quote_int: u64,
) -> IntegerSpreadSolution {
    if buy_price_per_item <= 0.0
        || sell_price_per_item <= 0.0
        || !buy_price_per_item.is_finite()
        || !sell_price_per_item.is_finite()
    {
        return IntegerSpreadSolution {
            executable: false,
            units: 0,
            buy_quote: 1,
            sell_quote: 1,
            min_units: 1,
            min_buy_quote: 1,
            min_sell_quote: 1,
        };
    }

    let mut min_units = 1u64;
    let mut min_buy_quote = ((buy_price_per_item - 1e-9).ceil()).max(1.0) as u64;
    let mut min_sell_quote = ((sell_price_per_item + 1e-9).floor()).max(1.0) as u64;

    if sell_price_per_item > buy_price_per_item {
        for u in 1..=50u64 {
            let bq = (((u as f64) * buy_price_per_item - 1e-9).ceil()).max(1.0) as u64;
            let sq = (((u as f64) * sell_price_per_item + 1e-9).floor()).max(1.0) as u64;
            if sq > bq {
                min_units = u;
                min_buy_quote = bq;
                min_sell_quote = sq;
                break;
            }
        }
    }

    if max_quote_int >= min_buy_quote && sell_price_per_item > buy_price_per_item {
        let max_u = (((max_quote_int as f64) / buy_price_per_item + 1e-9).floor()).max(1.0) as u64;
        let lo_u = max_u.saturating_sub(200).max(1);
        for u in (lo_u..=max_u).rev() {
            let bq = (((u as f64) * buy_price_per_item - 1e-9).ceil()).max(1.0) as u64;
            if bq > max_quote_int {
                continue;
            }
            let sq = (((u as f64) * sell_price_per_item + 1e-9).floor()).max(1.0) as u64;
            if sq > bq {
                return IntegerSpreadSolution {
                    executable: true,
                    units: u,
                    buy_quote: bq,
                    sell_quote: sq,
                    min_units,
                    min_buy_quote,
                    min_sell_quote,
                };
            }
        }
    }

    IntegerSpreadSolution {
        executable: false,
        units: 0,
        buy_quote: min_buy_quote,
        sell_quote: min_sell_quote,
        min_units,
        min_buy_quote,
        min_sell_quote,
    }
}

/// Compute strictly whole-integer execution steps (plus Step 0 auto-convert if needed).
fn simulate_route_execution_inner(
    legs: &[RouteLegInput],
    budget_amount: f64,
    budget_currency: &str,
    divine_to_exalt: f64,
    chaos_to_exalt: f64,
) -> ExecutionPlan {
    let budget_disp = canonical_anchor(budget_currency)
        .map(anchor_display)
        .unwrap_or(budget_currency)
        .to_string();
    let start_budget_int = budget_amount.floor() as u64;
    let budget_anchor = canonical_anchor(budget_currency);
    let first_have_anchor = legs.first().and_then(|leg| {
        canonical_anchor(&leg.have_asset).or_else(|| canonical_anchor(&leg.have_name))
    });
    let warning = match legs.first() {
        None => Some("No route legs provided."),
        Some(_) if !budget_amount.is_finite() || start_budget_int == 0 => {
            Some("The route requires a positive whole-unit funding balance.")
        }
        Some(leg) if !(budget_anchor.is_some() && first_have_anchor.is_some())
            && norm_asset(budget_currency) != norm_asset(&leg.have_asset)
            && norm_asset(budget_currency) != norm_asset(&leg.have_name) =>
        {
            Some("No quoted conversion is available from the funding asset to the first trade.")
        }
        _ => None,
    };

    if let Some(warning) = warning {
        return ExecutionPlan {
            steps: Vec::new(),
            executable: false,
            warning: Some(warning.to_string()),
            start_currency: budget_disp,
            start_budget_int,
            deployed_quote_int: 0,
            gross_return_quote_int: 0,
            net_profit_quote_int: 0,
            net_roi_pct: 0.0,
            whole_units: 0,
            budget_utilization_pct: 0.0,
            leftover_quote_int: start_budget_int,
            total_gold: 0,
        };
    }

    let div_rate = if divine_to_exalt > 0.0 {
        divine_to_exalt
    } else {
        150.0
    };
    let chaos_rate = if chaos_to_exalt > 0.0 {
        chaos_to_exalt
    } else {
        4.0
    };
    let mut steps = Vec::new();
    let mut first_have = legs[0].have_name.clone();
    let mut start_quote_int = start_budget_int;

    if let (Some(ba), Some(fa)) = (budget_anchor, first_have_anchor) {
        if ba != fa {
            let from_ex = anchor_exalt_value(ba, div_rate, chaos_rate);
            let to_ex = anchor_exalt_value(fa, div_rate, chaos_rate);
            let conv_rate = from_ex / to_ex.max(1e-9);
            let converted = (((start_budget_int as f64) * conv_rate + 1e-9).floor() as u64).max(1);
            let target_disp = anchor_display(fa).to_string();
            steps.push(ExecutionStep {
                step: 0,
                kind: "convert".to_string(),
                have_name: budget_disp,
                want_name: target_disp.clone(),
                have_qty: start_budget_int,
                want_qty: converted,
                rate: (conv_rate * 10000.0).round() / 10000.0,
                source: "Snapshot".to_string(),
                note: "Auto-convert budget to quote currency".to_string(),
            });
            first_have = target_disp;
            start_quote_int = converted;
        }
    }

    // Case 1: 2-leg roundtrip spread
    if legs.len() == 2 && norm_asset(&legs[0].have_asset) == norm_asset(&legs[1].want_asset) {
        let leg0 = &legs[0];
        let leg1 = &legs[1];
        let r0 = leg0.effective_ratio.max(0.0);
        let r1 = leg1.effective_ratio.max(0.0);
        let buy_price = if r0 > 0.0 { 1.0 / r0 } else { 0.0 };
        let sell_price = r1;
        let solved = solve_integer_spread(buy_price, sell_price, start_quote_int);
        let units_disp = if solved.executable {
            solved.units
        } else {
            solved.min_units
        };

        steps.push(ExecutionStep {
            step: 1,
            kind: "trade".to_string(),
            have_name: leg0.have_name.clone(),
            want_name: leg0.want_name.clone(),
            have_qty: solved.buy_quote,
            want_qty: units_disp,
            rate: (r0 * 100000.0).round() / 100000.0,
            source: leg0.source.clone(),
            note: format!("Fill {:.0}%", leg0.fillable_pct),
        });
        steps.push(ExecutionStep {
            step: 2,
            kind: "trade".to_string(),
            have_name: leg1.have_name.clone(),
            want_name: leg1.want_name.clone(),
            have_qty: units_disp,
            want_qty: solved.sell_quote,
            rate: (r1 * 100000.0).round() / 100000.0,
            source: leg1.source.clone(),
            note: format!("Fill {:.0}%", leg1.fillable_pct),
        });

        if solved.executable {
            let net_q = (solved.sell_quote as i64) - (solved.buy_quote as i64);
            let roi = if solved.buy_quote > 0 {
                (net_q as f64 / solved.buy_quote as f64) * 100.0
            } else {
                0.0
            };
            let util = (solved.buy_quote as f64 / start_quote_int.max(1) as f64) * 100.0;
            return ExecutionPlan {
                steps,
                executable: true,
                warning: None,
                start_currency: first_have,
                start_budget_int: start_quote_int,
                deployed_quote_int: solved.buy_quote,
                gross_return_quote_int: solved.sell_quote,
                net_profit_quote_int: net_q,
                net_roi_pct: (roi * 100.0).round() / 100.0,
                whole_units: units_disp,
                budget_utilization_pct: (util * 10.0).round() / 10.0,
                leftover_quote_int: start_quote_int.saturating_sub(solved.buy_quote),
                total_gold: 0,
            };
        }

        return ExecutionPlan {
            steps,
            executable: false,
            warning: Some(format!(
                "At {} {}, integer rounding yields no profitable trade. Minimum profitable bundle: {} {} -> {} {} -> {} {}.",
                start_quote_int,
                first_have,
                solved.min_buy_quote,
                first_have,
                solved.min_units,
                leg0.want_name,
                solved.min_sell_quote,
                first_have
            )),
            start_currency: first_have,
            start_budget_int: start_quote_int,
            deployed_quote_int: 0,
            gross_return_quote_int: 0,
            net_profit_quote_int: 0,
            net_roi_pct: 0.0,
            whole_units: 0,
            budget_utilization_pct: 0.0,
            leftover_quote_int: start_quote_int,
            total_gold: 0,
        };
    }

    // Case 2: Multi-hop cycle (>2 legs)
    let mut running = start_quote_int;
    let mut executable = running >= 1;
    for (idx, leg) in legs.iter().enumerate() {
        let ratio = leg.effective_ratio.max(0.0);
        let have_q = running.max(1);
        let raw_next = ((have_q as f64) * ratio + 1e-9).floor() as u64;
        if running < 1 || raw_next < 1 {
            executable = false;
        }
        let want_q = raw_next.max(1);
        steps.push(ExecutionStep {
            step: (idx + 1) as u32,
            kind: "trade".to_string(),
            have_name: leg.have_name.clone(),
            want_name: leg.want_name.clone(),
            have_qty: have_q,
            want_qty: want_q,
            rate: (ratio * 100000.0).round() / 100000.0,
            source: leg.source.clone(),
            note: format!("Fill {:.0}%", leg.fillable_pct),
        });
        running = raw_next;
    }

    let net_q = if executable {
        (running as i64) - (start_quote_int as i64)
    } else {
        0
    };
    if executable && net_q <= 0 {
        executable = false;
    }
    let roi = if executable && start_quote_int > 0 {
        (net_q as f64 / start_quote_int as f64) * 100.0
    } else {
        0.0
    };

    ExecutionPlan {
        steps,
        executable,
        warning: if executable {
            None
        } else {
            Some(format!(
                "Budget of {} {} is too small for whole-integer multi-hop execution.",
                start_quote_int, first_have
            ))
        },
        start_currency: first_have,
        start_budget_int: start_quote_int,
        deployed_quote_int: if executable { start_quote_int } else { 0 },
        gross_return_quote_int: if executable { running } else { 0 },
        net_profit_quote_int: net_q,
        net_roi_pct: (roi * 100.0).round() / 100.0,
        whole_units: if executable { running } else { 0 },
        budget_utilization_pct: if executable { 100.0 } else { 0.0 },
        leftover_quote_int: if executable { 0 } else { start_quote_int },
        total_gold: 0,
    }
}

pub fn simulate_route_execution(
    legs: &[RouteLegInput],
    budget_amount: f64,
    budget_currency: &str,
    divine_to_exalt: f64,
    chaos_to_exalt: f64,
    gold_cap: Option<u64>,
) -> ExecutionPlan {
    let mut plan = simulate_route_execution_inner(
        legs,
        budget_amount,
        budget_currency,
        divine_to_exalt,
        chaos_to_exalt,
    );
    plan.total_gold = plan
        .steps
        .iter()
        .map(|step| estimate_poe2_gold_fee(&step.want_name, step.want_qty))
        .fold(0u64, u64::saturating_add);
    if plan.executable && gold_cap.is_some_and(|cap| plan.total_gold > cap) {
        plan.executable = false;
        plan.warning = Some(format!(
            "Estimated gold fee {} exceeds the gold cap of {}.",
            plan.total_gold,
            gold_cap.unwrap()
        ));
        plan.deployed_quote_int = 0;
        plan.gross_return_quote_int = 0;
        plan.net_profit_quote_int = 0;
        plan.net_roi_pct = 0.0;
        plan.budget_utilization_pct = 0.0;
        plan.leftover_quote_int = plan.start_budget_int;
    }
    plan
}

fn strategy_label(strat: &str) -> &'static str {
    match strat {
        "match_top" => "Match Top Book",
        "patient_wall" => "Patient Wall-Beat",
        "instant_sweep" => "Instant Sweep",
        _ => "Fast Undercut (Queue #1)",
    }
}

fn pick_tick(price: f64, spread: f64) -> f64 {
    if spread <= 0.0 {
        return 0.0;
    }
    let base: f64 = if price >= 10.0 && spread >= 4.0 {
        1.0
    } else if price >= 1.0 && spread >= 0.3 {
        0.05
    } else {
        0.01
    };
    base.min((spread * 0.15).max(0.01))
}

fn tier_price_oriented(t: &TierPayload, reversed: bool) -> Option<f64> {
    if reversed {
        if t.right > 0.0 && t.left > 0.0 {
            Some(t.left / t.right)
        } else {
            None
        }
    } else {
        tier_have_per_want(t)
    }
}

/// Build an actionable, whole-unit `TradePlan` from a live `LiveOrderBook` and strategy.
pub fn build_trade_plan(
    book: &LiveOrderBook,
    strategy: &str,
    budget: f64,
    budget_currency: &str,
    divine_to_exalt: f64,
    chaos_to_exalt: f64,
    slope_24h_pct: Option<f64>,
    gold_cap: Option<u64>,
) -> Option<TradePlan> {
    let avail_tiers: Vec<&TierPayload> = book.available.iter().filter(|t| !t.is_tail).collect();
    let comp_tiers: Vec<&TierPayload> = book.competing.iter().filter(|t| !t.is_tail).collect();
    let avail_tiers = if avail_tiers.is_empty() {
        book.available.iter().collect::<Vec<_>>()
    } else {
        avail_tiers
    };
    let comp_tiers = if comp_tiers.is_empty() {
        book.competing.iter().collect::<Vec<_>>()
    } else {
        comp_tiers
    };
    let best_avail = *avail_tiers.first()?;
    let best_comp = *comp_tiers.first()?;

    let reversed_orientation =
        best_avail.left > best_avail.right && best_comp.left > best_comp.right;
    let want_disp = book
        .want_name
        .clone()
        .unwrap_or_else(|| book.want_asset.clone());
    let have_disp = book
        .have_name
        .clone()
        .unwrap_or_else(|| book.have_asset.clone());

    let (item_name, quote_name, buy_section, sell_section, buy_tiers, sell_tiers) =
        if reversed_orientation {
            (
                have_disp,
                want_disp,
                "available",
                "competing",
                avail_tiers,
                comp_tiers,
            )
        } else {
            (
                want_disp,
                have_disp,
                "competing",
                "available",
                comp_tiers,
                avail_tiers,
            )
        };

    let mut buy_tier = buy_tiers[0];
    let mut sell_tier = sell_tiers[0];
    let mut skipped_thin_sell = false;

    if strategy != "instant_sweep"
        && sell_tiers.len() >= 2
        && sell_tiers[0].stock > 0
        && (sell_tiers[0].stock as f64) < (100.0_f64).max((sell_tiers[1].stock as f64) * 0.08)
        && sell_tiers[1].stock >= sell_tiers[0].stock * 5
    {
        skipped_thin_sell = true;
        sell_tier = sell_tiers[1];
    }

    if strategy == "patient_wall" && buy_tiers.len() >= 2 && buy_tiers[0].stock > 0 {
        for cand in buy_tiers.iter().skip(1).take(3) {
            if cand.stock >= buy_tiers[0].stock * 4 {
                buy_tier = cand;
                break;
            }
        }
    }

    let raw_buy = tier_price_oriented(buy_tier, reversed_orientation)?;
    let raw_sell = tier_price_oriented(sell_tier, reversed_orientation)?;
    if raw_buy <= 0.0 || raw_sell <= 0.0 {
        return None;
    }

    let raw_spread = raw_sell - raw_buy;
    let (rec_buy, rec_sell) =
        if (strategy == "fast_undercut" || strategy == "patient_wall") && raw_spread > 0.0 {
            let bt = pick_tick(raw_buy, raw_spread);
            let st = pick_tick(raw_sell, raw_spread);
            (
                ((raw_buy + bt) * 10000.0).round() / 10000.0,
                ((raw_sell - st) * 10000.0).round() / 10000.0,
            )
        } else {
            (
                (raw_buy * 10000.0).round() / 10000.0,
                (raw_sell * 10000.0).round() / 10000.0,
            )
        };

    let spread_quote = rec_sell - rec_buy;
    let roi_pct = if rec_buy > 0.0 {
        (spread_quote / rec_buy) * 100.0
    } else {
        0.0
    };

    let div_rate = if divine_to_exalt > 0.0 {
        divine_to_exalt
    } else {
        150.0
    };
    let chaos_rate = if chaos_to_exalt > 0.0 {
        chaos_to_exalt
    } else {
        4.0
    };
    let quote_anchor = canonical_anchor(&quote_name);
    let quote_exalt = quote_anchor
        .map(|a| anchor_exalt_value(a, div_rate, chaos_rate))
        .unwrap_or(1.0);
    let budget_anchor = canonical_anchor(budget_currency);
    let budget_exalt = budget_anchor
        .map(|a| anchor_exalt_value(a, div_rate, chaos_rate))
        .unwrap_or(1.0);

    let mut step0_text = None;
    let budget_in_quote = if let (Some(ba), Some(qa)) = (budget_anchor, quote_anchor) {
        if ba != qa {
            let conv_rate = budget_exalt / quote_exalt.max(1e-9);
            let b_int = (budget.max(0.0).floor() as u64).max(1);
            let conv_q = ((b_int as f64) * conv_rate + 1e-9).floor() as u64;
            step0_text = Some(format!(
                "Convert (Have: {} {} -> Want: {} {}) @ 1:{:.2}",
                b_int,
                anchor_display(ba),
                conv_q,
                quote_name,
                conv_rate
            ));
            conv_q as f64
        } else {
            (budget.max(0.0) * budget_exalt) / quote_exalt.max(1e-9)
        }
    } else {
        (budget.max(0.0) * budget_exalt) / quote_exalt.max(1e-9)
    };

    let budget_int_cap = (budget_in_quote + 1e-9).floor().max(0.0) as u64;
    let solved = solve_integer_spread(rec_buy, rec_sell, budget_int_cap);
    let whole_units = if solved.executable { solved.units } else { 0 };
    let (
        deployed_quote,
        reserve_quote,
        gross_return_quote,
        budget_profit_quote,
        dep_u,
        gross_u,
        units_disp,
    ) = if solved.executable {
        let dep = solved.buy_quote as f64;
        let gross = solved.sell_quote as f64;
        (
            dep,
            (budget_in_quote - dep).max(0.0),
            gross,
            (solved.sell_quote - solved.buy_quote) as f64,
            solved.buy_quote,
            solved.sell_quote,
            solved.units,
        )
    } else {
        (
            0.0,
            budget_in_quote.max(0.0),
            0.0,
            0.0,
            solved.min_buy_quote,
            solved.min_sell_quote,
            solved.min_units,
        )
    };

    let budget_profit_exalt = budget_profit_quote * quote_exalt;
    let budget_profit_divine = budget_profit_exalt / div_rate;

    let (step1_text, step2_text) = if reversed_orientation {
        (
            format!(
                "Swap pair (Want: {} {}, Have: {} {}) @ {:.2}",
                units_disp, item_name, dep_u, quote_name, rec_buy
            ),
            format!(
                "On THIS screen (Want: {} {}, Have: {} {}) @ {:.2}",
                gross_u, quote_name, units_disp, item_name, rec_sell
            ),
        )
    } else {
        (
            format!(
                "On THIS screen (Want: {} {}, Have: {} {}) @ {:.2}",
                units_disp, item_name, dep_u, quote_name, rec_buy
            ),
            format!(
                "Swap pair (Want: {} {}, Have: {} {}) @ {:.2}",
                gross_u, quote_name, units_disp, item_name, rec_sell
            ),
        )
    };

    let s_label = strategy_label(strategy);
    let step0_gold = if step0_text.is_some() {
        estimate_poe2_gold_fee(&quote_name, budget_int_cap)
    } else {
        0
    };
    let total_gold = step0_gold
        .saturating_add(estimate_poe2_gold_fee(&item_name, units_disp))
        .saturating_add(estimate_poe2_gold_fee(&quote_name, gross_u));
    let (verdict, verdict_reason) = if gold_cap.is_some_and(|cap| total_gold > cap) {
        (
            "NO_GOLD",
            format!(
                "Estimated gold fee {} exceeds cap of {}",
                total_gold,
                gold_cap.unwrap()
            ),
        )
    } else if slope_24h_pct.map(|s| s <= -8.0).unwrap_or(false) {
        (
            "AVOID",
            format!("Falling knife ({:+.1}% 24h)", slope_24h_pct.unwrap_or(0.0)),
        )
    } else if spread_quote <= 0.0 {
        ("AVOID", "Negative / zero spread".to_string())
    } else if whole_units < 1 {
        (
            "NO_BUDGET",
            format!("Need >= {} {} for 1 whole unit", dep_u, quote_name),
        )
    } else if roi_pct < 1.5 {
        ("TIGHT", format!("Tight margin (+{:.2}%)", roi_pct))
    } else {
        ("FLIP", format!("+{:.1}% ({})", roi_pct, s_label))
    };

    Some(TradePlan {
        strategy: strategy.to_string(),
        strategy_label: s_label.to_string(),
        item_name,
        quote_name,
        reversed_orientation,
        buy_section: buy_section.to_string(),
        sell_section: sell_section.to_string(),
        recommended_buy_price: rec_buy,
        recommended_sell_price: rec_sell,
        spread_quote,
        roi_pct,
        whole_units,
        deployed_quote,
        reserve_quote,
        gross_return_quote,
        budget_profit_quote: if verdict == "NO_GOLD" { 0.0 } else { budget_profit_quote },
        budget_profit_exalt: if verdict == "NO_GOLD" { 0.0 } else { budget_profit_exalt },
        budget_profit_divine: if verdict == "NO_GOLD" { 0.0 } else { budget_profit_divine },
        step0_text,
        step1_text,
        step2_text,
        verdict: verdict.to_string(),
        verdict_reason,
        skipped_thin_sell,
        total_gold,
        min_buy_quote: solved.min_buy_quote,
        min_units: solved.min_units,
        min_sell_quote: solved.min_sell_quote,
    })
}

/// Solves Taker (instant execution) and Maker (1-tick undercut spread capture) pathways from a
/// live scanned PoE 2 order book, sized to `held_have_qty`.
///
/// - Outputs exact whole-number `Want : Have` ratios for PoE 2's Currency Exchange UI.
/// - Flags bait walls (top tier stock `<= 3` with next-tier jump `>= 1.5%`).
/// - Flags deep competing queues (`>= 500` units).
/// - Flags Live-vs-API drift (`> 5%`) when `api_ref_rate` (in `have_per_want`) is provided.
pub fn solve_live_book_pathways(
    book: &LiveOrderBook,
    held_have_qty: f64,
    api_ref_rate: Option<f64>,
) -> Vec<FlipPathway> {
    let source = if book.is_live {
        "LIVE".to_string()
    } else {
        "GGG_1H".to_string()
    };

    let avail_tiers: Vec<&TierPayload> = book
        .available
        .iter()
        .filter(|t| !t.is_tail && tier_have_per_want(t).is_some())
        .collect();
    let comp_tiers: Vec<&TierPayload> = book
        .competing
        .iter()
        .filter(|t| !t.is_tail && tier_have_per_want(t).is_some())
        .collect();

    let best_avail_hpw = avail_tiers
        .first()
        .and_then(|t| tier_have_per_want(t))
        .or_else(|| {
            if book.market_ratio > 0.0 && book.market_ratio.is_finite() {
                Some(book.market_ratio)
            } else {
                None
            }
        });

    let Some(avail_top_hpw) = best_avail_hpw else {
        return Vec::new();
    };

    let comp_top_hpw = comp_tiers
        .first()
        .and_then(|t| tier_have_per_want(t))
        .unwrap_or(avail_top_hpw * 0.97);

    let comp_queue_depth: u64 = comp_tiers
        .first()
        .map(|t| t.stock.max(0) as u64)
        .unwrap_or(0);

    let avail_bait = detect_bait_wall(&book.available);
    let comp_bait = detect_bait_wall(&book.competing);

    // Check Live-vs-API drift (> 5%)
    let drift_warning = api_ref_rate.and_then(|ref_rate| {
        if ref_rate <= 0.0 || !ref_rate.is_finite() {
            return None;
        }
        let drift_pct = ((avail_top_hpw - ref_rate) / ref_rate) * 100.0;
        if drift_pct.abs() > 5.0 {
            Some(format!(
                "Live book drifted {:+.1}% vs 1h API ({:.2} vs {:.2} {} per {})",
                drift_pct, avail_top_hpw, ref_rate, book.have_asset, book.want_asset
            ))
        } else {
            None
        }
    });

    let budget_u64 = held_have_qty.max(0.0).floor() as u64;
    let mut pathways = Vec::new();

    // -------------------------------------------------------------------------
    // 1. TAKER PATHWAY (Instant walk of `Available Trades` up to `held_have_qty`)
    // -------------------------------------------------------------------------
    {
        let mut warnings = Vec::new();
        if let Some(ref dw) = drift_warning {
            warnings.push(dw.clone());
        }
        let mut bait_flag = false;
        if let Some((stock, jump_pct)) = avail_bait {
            bait_flag = true;
            warnings.push(format!(
                "Bait wall on Available top tier: only {stock} units before price jumps {jump_pct:.1}%"
            ));
        }

        let mut remaining_have = budget_u64;
        let mut filled_want: u64 = 0;
        let mut spent_have: u64 = 0;

        if !avail_tiers.is_empty() && remaining_have > 0 {
            for tier in &avail_tiers {
                if remaining_have == 0 {
                    break;
                }
                let Some(hpw) = tier_have_per_want(tier) else {
                    continue;
                };
                let tier_cap = if tier.stock > 0 {
                    Some(tier.stock as u64)
                } else {
                    None
                };
                let (w_qty, h_qty) = size_whole_order_for_budget(hpw, remaining_have, tier_cap);
                if w_qty > 0 && h_qty > 0 {
                    filled_want += w_qty;
                    spent_have += h_qty;
                    remaining_have = remaining_have.saturating_sub(h_qty);
                }
            }
        } else if remaining_have > 0 {
            let (w_qty, h_qty) = size_whole_order_for_budget(avail_top_hpw, remaining_have, None);
            filled_want = w_qty;
            spent_have = h_qty;
        }

        // If user holds less than 1 unit of `want_asset`, still emit minimum reference sizing with warning
        if filled_want == 0 {
            let min_have = avail_top_hpw.ceil().max(1.0) as u64;
            warnings.push(format!(
                "Held balance ({:.0} {}) is below 1 {} minimum ({} {} needed)",
                held_have_qty, book.have_asset, book.want_asset, min_have, book.have_asset
            ));
            filled_want = 1;
            spent_have = min_have;
        }

        let leg1_rate = (filled_want as f64) / (spent_have.max(1) as f64);
        let leg1_gold = estimate_poe2_gold_fee(&book.want_asset, filled_want);

        // Reference exit leg: selling `filled_want` back at best competing or API reference
        let exit_hpw = api_ref_rate
            .filter(|&r| r > avail_top_hpw)
            .unwrap_or(avail_top_hpw);
        let exit_have_qty = ((filled_want as f64) * exit_hpw).floor().max(1.0) as u64;
        let leg2_gold = estimate_poe2_gold_fee(&book.have_asset, exit_have_qty);

        let total_gold = leg1_gold + leg2_gold;
        let input_qty = spent_have as f64;
        let output_qty = exit_have_qty as f64;
        let profit_qty = output_qty - input_qty;
        let roi_pct = if input_qty > 0.0 {
            (profit_qty / input_qty) * 100.0
        } else {
            0.0
        };
        let profit_per_10k_gold = if total_gold > 0 {
            profit_qty / ((total_gold as f64) / 10_000.0)
        } else {
            0.0
        };

        pathways.push(FlipPathway {
            id: format!("{}-taker", book.id),
            mode: "TAKER".to_string(),
            legs: vec![
                PathwayLeg {
                    from_asset: book.have_asset.clone(),
                    to_asset: book.want_asset.clone(),
                    source: source.clone(),
                    want_qty: filled_want,
                    have_qty: spent_have,
                    rate: leg1_rate,
                    gold_cost: leg1_gold,
                    queue_depth: 0,
                    bait_wall_warning: bait_flag,
                },
                PathwayLeg {
                    from_asset: book.want_asset.clone(),
                    to_asset: book.have_asset.clone(),
                    source: if api_ref_rate.map(|r| r > avail_top_hpw).unwrap_or(false) {
                        "GGG_1H".to_string()
                    } else {
                        source.clone()
                    },
                    want_qty: exit_have_qty,
                    have_qty: filled_want,
                    rate: exit_hpw,
                    gold_cost: leg2_gold,
                    queue_depth: avail_tiers
                        .first()
                        .map(|t| t.stock.max(0) as u64)
                        .unwrap_or(0),
                    bait_wall_warning: false,
                },
            ],
            input_asset: book.have_asset.clone(),
            input_qty,
            output_qty,
            profit_qty,
            roi_pct,
            total_gold,
            profit_per_10k_gold,
            drift_warning: drift_warning.clone(),
            warnings,
        });
    }

    // -------------------------------------------------------------------------
    // 2. MAKER PATHWAY (1-tick undercut ahead of `Competing Trades`, exit inside `Available`)
    // -------------------------------------------------------------------------
    {
        let mut warnings = Vec::new();
        if let Some(ref dw) = drift_warning {
            warnings.push(dw.clone());
        }
        let mut bait_flag = false;
        if let Some((stock, jump_pct)) = avail_bait {
            bait_flag = true;
            warnings.push(format!(
                "Bait wall on Available top tier: only {stock} units before price jumps {jump_pct:.1}%"
            ));
        }
        if let Some((stock, jump_pct)) = comp_bait {
            bait_flag = true;
            warnings.push(format!(
                "Bait wall on Competing top tier: only {stock} units before bid drops {jump_pct:.1}%"
            ));
        }
        if comp_queue_depth >= 500 {
            warnings.push(format!(
                "Deep competing queue: {comp_queue_depth} units competing at top bid"
            ));
        }

        // Compute 1-tick undercut bid (slightly better than `comp_top_hpw` to jump the queue,
        // while remaining strictly cheaper than `avail_top_hpw` so we don't accidentally Taker-fill!).
        let spread = (avail_top_hpw - comp_top_hpw).max(0.0);
        let tick = if spread > 0.0 {
            (spread * 0.15).clamp(0.01, 0.50).min(spread * 0.45)
        } else {
            0.0
        };
        let maker_buy_hpw = if spread > 0.02 {
            (comp_top_hpw + tick).min(avail_top_hpw - 0.01)
        } else {
            comp_top_hpw
        };

        // Determine whole-number Maker entry sized to `held_have_qty`
        let (mut maker_want, mut maker_have) = if budget_u64 > 0 {
            let effective_ask_hpw = if avail_bait.is_some() && avail_tiers.len() >= 2 {
                tier_have_per_want(avail_tiers[1]).unwrap_or(avail_top_hpw)
            } else {
                avail_top_hpw
            };
            let sell_tick = if spread > 0.02 {
                (spread * 0.10).clamp(0.01, 0.25)
            } else {
                0.0
            };
            let maker_sell_hpw = (effective_ask_hpw - sell_tick).max(maker_buy_hpw);
            let solved = solve_integer_spread(maker_buy_hpw, maker_sell_hpw, budget_u64);
            if solved.executable {
                (solved.units, solved.buy_quote)
            } else {
                size_whole_order_for_budget(maker_buy_hpw, budget_u64, None)
            }
        } else {
            (0, 0)
        };

        if maker_want == 0 {
            let min_have = maker_buy_hpw.ceil().max(1.0) as u64;
            warnings.push(format!(
                "Held balance ({:.0} {}) is below 1 {} Maker entry ({} {} needed)",
                held_have_qty, book.have_asset, book.want_asset, min_have, book.have_asset
            ));
            maker_want = 1;
            maker_have = min_have;
        }

        // Maker exit: sell `maker_want` back for `have_asset` 1 tick inside `avail_top_hpw`
        // (or at second tier if top tier is a bait wall!)
        let effective_ask_hpw = if avail_bait.is_some() && avail_tiers.len() >= 2 {
            tier_have_per_want(avail_tiers[1]).unwrap_or(avail_top_hpw)
        } else {
            avail_top_hpw
        };
        let sell_tick = if spread > 0.02 {
            (spread * 0.10).clamp(0.01, 0.25)
        } else {
            0.0
        };
        let maker_sell_hpw = (effective_ask_hpw - sell_tick).max(maker_buy_hpw);
        let exit_have = ((maker_want as f64) * maker_sell_hpw).round().max(1.0) as u64;

        let leg1_rate = (maker_want as f64) / (maker_have.max(1) as f64);
        let leg2_rate = (exit_have as f64) / (maker_want.max(1) as f64);
        let leg1_gold = estimate_poe2_gold_fee(&book.want_asset, maker_want);
        let leg2_gold = estimate_poe2_gold_fee(&book.have_asset, exit_have);
        let total_gold = leg1_gold + leg2_gold;

        let input_qty = maker_have as f64;
        let output_qty = exit_have as f64;
        let profit_qty = output_qty - input_qty;
        let roi_pct = if input_qty > 0.0 {
            (profit_qty / input_qty) * 100.0
        } else {
            0.0
        };
        let profit_per_10k_gold = if total_gold > 0 {
            profit_qty / ((total_gold as f64) / 10_000.0)
        } else {
            0.0
        };

        pathways.push(FlipPathway {
            id: format!("{}-maker", book.id),
            mode: "MAKER".to_string(),
            legs: vec![
                PathwayLeg {
                    from_asset: book.have_asset.clone(),
                    to_asset: book.want_asset.clone(),
                    source: source.clone(),
                    want_qty: maker_want,
                    have_qty: maker_have,
                    rate: leg1_rate,
                    gold_cost: leg1_gold,
                    queue_depth: comp_queue_depth,
                    bait_wall_warning: bait_flag,
                },
                PathwayLeg {
                    from_asset: book.want_asset.clone(),
                    to_asset: book.have_asset.clone(),
                    source,
                    want_qty: exit_have,
                    have_qty: maker_want,
                    rate: leg2_rate,
                    gold_cost: leg2_gold,
                    queue_depth: avail_tiers
                        .first()
                        .map(|t| t.stock.max(0) as u64)
                        .unwrap_or(0),
                    bait_wall_warning: avail_bait.is_some(),
                },
            ],
            input_asset: book.have_asset.clone(),
            input_qty,
            output_qty,
            profit_qty,
            roi_pct,
            total_gold,
            profit_per_10k_gold,
            drift_warning,
            warnings,
        });
    }

    pathways
}

/// Bounded DFS multi-hop arbitrage solver (2..=5 hops returning to `start_asset`),
/// supporting ANY arbitrary PoE 2 currencies and ranking by net profit & Gold efficiency.
pub fn find_multi_hop_opportunities(
    edges: &[MarketEdge],
    start_asset: &str,
    budget_qty: f64,
    max_steps: usize,
) -> Vec<FlipPathway> {
    if edges.is_empty() || budget_qty <= 0.0 || !budget_qty.is_finite() {
        return Vec::new();
    }

    let max_hops = max_steps.clamp(2, 5);
    let start_norm = norm_asset(start_asset);

    // Build adjacency list keyed by normalized asset ID, sorted by liquidity (top 24 per node)
    let mut adj: HashMap<String, Vec<usize>> = HashMap::new();
    for (idx, edge) in edges.iter().enumerate() {
        if edge.rate > 0.0 && edge.rate.is_finite() && edge.liquidity_from > 0.0 {
            adj.entry(norm_asset(&edge.from_asset))
                .or_default()
                .push(idx);
        }
    }
    for list in adj.values_mut() {
        list.sort_by(|&a, &b| {
            edges[b]
                .liquidity_from
                .partial_cmp(&edges[a].liquidity_from)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        list.truncate(24);
    }

    let mut found_cycles: Vec<Vec<usize>> = Vec::new();
    let mut visited: HashSet<String> = HashSet::new();
    let mut path: Vec<usize> = Vec::new();

    #[allow(clippy::too_many_arguments)]
    fn dfs(
        curr: &str,
        start: &str,
        max_hops: usize,
        adj: &HashMap<String, Vec<usize>>,
        edges: &[MarketEdge],
        visited: &mut HashSet<String>,
        path: &mut Vec<usize>,
        out: &mut Vec<Vec<usize>>,
    ) {
        if path.len() >= max_hops || out.len() >= 2_500 {
            return;
        }
        let Some(next_edges) = adj.get(curr) else {
            return;
        };
        for &eidx in next_edges {
            let to = norm_asset(&edges[eidx].to_asset);
            if to == curr {
                continue;
            }
            if to == start {
                if path.len() + 1 >= 2 {
                    let mut cycle = path.clone();
                    cycle.push(eidx);
                    out.push(cycle);
                }
                continue;
            }
            if visited.contains(&to) || path.len() + 1 >= max_hops {
                continue;
            }
            visited.insert(to.clone());
            path.push(eidx);
            dfs(&to, start, max_hops, adj, edges, visited, path, out);
            path.pop();
            visited.remove(&to);
        }
    }

    dfs(
        &start_norm,
        &start_norm,
        max_hops,
        &adj,
        edges,
        &mut visited,
        &mut path,
        &mut found_cycles,
    );

    let mut pathways = Vec::new();

    for (cycle_idx, cycle) in found_cycles.into_iter().enumerate() {
        // Compute bottleneck starting input respecting `budget_qty` and every leg's `liquidity_from`
        let mut cumulative_rate = 1.0f64;
        let mut max_start_input = budget_qty;
        for &eidx in &cycle {
            let e = &edges[eidx];
            if cumulative_rate > 0.0 {
                max_start_input = max_start_input.min(e.liquidity_from / cumulative_rate);
            }
            cumulative_rate *= e.rate;
        }

        if cumulative_rate <= 1.0001 {
            continue;
        }

        let start_qty = max_start_input.floor();
        if start_qty < 1.0 {
            continue;
        }

        let mut curr_qty = start_qty as u64;
        let mut deployed_start_qty = curr_qty;
        let mut legs = Vec::with_capacity(cycle.len());
        let mut warnings = Vec::new();
        let mut total_gold = 0u64;
        let mut valid_chain = true;

        for (leg_idx, &eidx) in cycle.iter().enumerate() {
            let e = &edges[eidx];
            let next_qty = ((curr_qty as f64) * e.rate).floor() as u64;
            if next_qty == 0 {
                valid_chain = false;
                break;
            }
            let leg_have_qty = if leg_idx == 0 {
                let spent = (((next_qty as f64) / e.rate - 1e-9).ceil() as u64)
                    .max(1)
                    .min(curr_qty);
                deployed_start_qty = spent;
                spent
            } else {
                curr_qty
            };
            let gold = if e.gold_per_unit_to > 0 {
                (e.gold_per_unit_to.saturating_mul(next_qty)).max(25)
            } else {
                estimate_poe2_gold_fee(&e.to_asset, next_qty)
            };
            total_gold = total_gold.saturating_add(gold);

            if e.bait_wall {
                warnings.push(format!(
                    "Bait wall warning on {} -> {}",
                    e.from_asset, e.to_asset
                ));
            }
            if e.queue_depth >= 500 {
                warnings.push(format!(
                    "Deep queue ({} units) on {} -> {}",
                    e.queue_depth, e.from_asset, e.to_asset
                ));
            }

            legs.push(PathwayLeg {
                from_asset: e.from_asset.clone(),
                to_asset: e.to_asset.clone(),
                source: e.source.clone(),
                want_qty: next_qty,
                have_qty: leg_have_qty,
                rate: e.rate,
                gold_cost: gold,
                queue_depth: e.queue_depth,
                bait_wall_warning: e.bait_wall,
            });
            curr_qty = next_qty;
        }

        if !valid_chain {
            continue;
        }

        let input_qty = deployed_start_qty as f64;
        let output_qty = curr_qty as f64;
        let profit_qty = output_qty - input_qty;
        if profit_qty <= 0.0 {
            continue;
        }

        let roi_pct = (profit_qty / input_qty) * 100.0;
        let profit_per_10k_gold = if total_gold > 0 {
            profit_qty / ((total_gold as f64) / 10_000.0)
        } else {
            0.0
        };

        let all_live = legs.iter().all(|l| l.source == "LIVE");
        let mode = if all_live { "TAKER" } else { "MAKER" }.to_string();

        pathways.push(FlipPathway {
            id: format!("cycle-{}-{}-{}", start_norm, legs.len(), cycle_idx),
            mode,
            legs,
            input_asset: start_asset.to_string(),
            input_qty,
            output_qty,
            profit_qty,
            roi_pct,
            total_gold,
            profit_per_10k_gold,
            drift_warning: None,
            warnings,
        });
    }

    // Rank by blended net profit & Gold efficiency (higher profit + higher profit/10k Gold first)
    pathways.sort_by(|a, b| {
        let score_a = a.profit_qty * (1.0 + a.profit_per_10k_gold.max(0.0).ln_1p());
        let score_b = b.profit_qty * (1.0 + b.profit_per_10k_gold.max(0.0).ln_1p());
        score_b
            .partial_cmp(&score_a)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| {
                b.profit_qty
                    .partial_cmp(&a.profit_qty)
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
    });

    pathways
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gold_cap_counts_conversion_and_each_route_leg() {
        let legs = vec![
            RouteLegInput { have_asset: "exalted".into(), want_asset: "chaos".into(), have_name: "Exalted Orb".into(), want_name: "Chaos Orb".into(), effective_ratio: 1.0, source: "test".into(), fillable_pct: 100.0 },
            RouteLegInput { have_asset: "chaos".into(), want_asset: "exalted".into(), have_name: "Chaos Orb".into(), want_name: "Exalted Orb".into(), effective_ratio: 2.0, source: "test".into(), fillable_pct: 100.0 },
        ];
        let unlimited = simulate_route_execution(&legs, 1.0, "divine", 2.0, 4.0, None);
        assert!(unlimited.executable);
        assert_eq!(unlimited.total_gold, 300 + 240 + 600);
        assert!(!simulate_route_execution(&legs, 1.0, "divine", 2.0, 4.0, Some(1139)).executable);
        assert!(simulate_route_execution(&legs, 1.0, "divine", 2.0, 4.0, Some(1140)).executable);
        assert_eq!(estimate_poe2_gold_fee("exalted", 1), estimate_poe2_gold_fee("Exalted Orb", 1));
    }

    #[test]
    fn live_book_detects_bait_wall_deep_queue_and_drift() {
        let book = LiveOrderBook {
            id: "div-ex-1".into(),
            timestamp_ms: 1_700_000_000_000,
            want_asset: "Divine Orb".into(),
            have_asset: "Exalted Orb".into(),
            want_name: None,
            have_name: None,
            want_icon_url: None,
            have_icon_url: None,
            market_ratio: 108.80,
            available: vec![
                TierPayload {
                    left: 1.0,
                    right: 108.80,
                    stock: 2, // bait wall <= 3!
                    is_tail: false,
                    bbox: None,
                },
                TierPayload {
                    left: 1.0,
                    right: 112.00, // +2.9% jump!
                    stock: 90,
                    is_tail: false,
                    bbox: None,
                },
            ],
            competing: vec![TierPayload {
                left: 1.0,
                right: 105.00,
                stock: 640, // deep queue >= 500!
                is_tail: false,
                bbox: None,
            }],
            is_live: true,
        };

        // API ref rate 100.0 -> Live 108.80 is +8.8% drift (> 5%)
        let res = solve_live_book_pathways(&book, 500.0, Some(100.0));
        assert_eq!(res.len(), 2);
        let taker = res.iter().find(|p| p.mode == "TAKER").unwrap();
        let maker = res.iter().find(|p| p.mode == "MAKER").unwrap();

        assert!(taker.legs[0].bait_wall_warning);
        assert!(taker.drift_warning.is_some());
        assert!(maker.legs[0].queue_depth >= 500);
        assert!(maker
            .warnings
            .iter()
            .any(|w| w.contains("Deep competing queue")));
        assert!(maker.profit_qty > 0.0);
        assert!(maker.legs[0].have_qty <= 500);
        assert!(taker.legs[0].have_qty <= 500);
    }

    #[test]
    fn multi_hop_finds_arbitrary_non_anchor_cycle() {
        let edges = vec![
            MarketEdge {
                from_asset: "Orb of Annulment".into(),
                to_asset: "Vaal Orb".into(),
                rate: 6.0,
                source: "LIVE".into(),
                liquidity_from: 50.0,
                gold_per_unit_to: 80,
                queue_depth: 10,
                bait_wall: false,
            },
            MarketEdge {
                from_asset: "Vaal Orb".into(),
                to_asset: "Simulacrum Splinter".into(),
                rate: 4.0,
                source: "GGG_1H".into(),
                liquidity_from: 300.0,
                gold_per_unit_to: 15,
                queue_depth: 20,
                bait_wall: false,
            },
            MarketEdge {
                from_asset: "Simulacrum Splinter".into(),
                to_asset: "Orb of Annulment".into(),
                rate: 1.0 / 20.0, // 6 * 4 / 20 = 1.20 (+20% cycle!)
                source: "SCOUT".into(),
                liquidity_from: 1000.0,
                gold_per_unit_to: 250,
                queue_depth: 5,
                bait_wall: false,
            },
        ];

        let opps = find_multi_hop_opportunities(&edges, "Orb of Annulment", 20.0, 4);
        assert_eq!(opps.len(), 1);
        assert_eq!(opps[0].legs.len(), 3);
        assert_eq!(opps[0].input_qty, 20.0);
        assert_eq!(opps[0].output_qty, 24.0);
        assert!((opps[0].profit_qty - 4.0).abs() < 1e-6);
        assert!((opps[0].roi_pct - 20.0).abs() < 1e-6);
        assert!(opps[0].total_gold > 0);
        assert!(opps[0].profit_per_10k_gold > 0.0);
    }

    #[test]
    fn solve_integer_spread_rejects_impossible_fractional_budget() {
        // Buy at 108.5 ex, sell at 110.2 ex, budget 50 ex -> cannot buy 1 unit
        let sol = solve_integer_spread(108.5, 110.2, 50);
        assert!(!sol.executable);
        assert_eq!(sol.units, 0);
        assert_eq!(sol.min_units, 1);
        assert_eq!(sol.min_buy_quote, 109);
        assert_eq!(sol.min_sell_quote, 110);

        // With 250 ex budget -> 2 units: buy ceil(217)=217, sell floor(220.4)=220 (+3 ex)
        let sol_ok = solve_integer_spread(108.5, 110.2, 250);
        assert!(sol_ok.executable);
        assert_eq!(sol_ok.units, 2);
        assert_eq!(sol_ok.buy_quote, 217);
        assert_eq!(sol_ok.sell_quote, 220);
    }

    #[test]
    fn simulate_route_execution_step0_auto_convert_and_multi_hop() {
        let legs = vec![
            RouteLegInput {
                have_asset: "exalted".into(),
                want_asset: "chaos".into(),
                have_name: "Exalted Orb".into(),
                want_name: "Chaos Orb".into(),
                effective_ratio: 0.25, // 4 ex per chaos
                source: "GGG_1H".into(),
                fillable_pct: 100.0,
            },
            RouteLegInput {
                have_asset: "chaos".into(),
                want_asset: "exalted".into(),
                have_name: "Chaos Orb".into(),
                want_name: "Exalted Orb".into(),
                effective_ratio: 4.5, // sell 1 chaos for 4.5 ex
                source: "GGG_1H".into(),
                fillable_pct: 100.0,
            },
        ];
        // Start with 2 Divine Orbs @ 150 ex/div = 300 ex
        let plan = simulate_route_execution(&legs, 2.0, "divine", 150.0, 4.0, None);
        assert!(plan.executable);
        assert_eq!(plan.steps[0].kind, "convert");
        assert_eq!(plan.steps[0].have_qty, 2);
        assert_eq!(plan.steps[0].want_qty, 300);
        assert_eq!(plan.whole_units, 75);
        assert_eq!(plan.deployed_quote_int, 300);
        assert_eq!(plan.gross_return_quote_int, 337);
        assert_eq!(plan.net_profit_quote_int, 37);
    }

    #[test]
    fn build_trade_plan_handles_strategies_and_no_budget() {
        let book = LiveOrderBook {
            id: "b1".into(),
            timestamp_ms: 1_700_000_000_000,
            want_asset: "divine".into(),
            have_asset: "exalted".into(),
            want_name: Some("Divine Orb".into()),
            have_name: Some("Exalted Orb".into()),
            want_icon_url: None,
            have_icon_url: None,
            market_ratio: 150.0,
            available: vec![TierPayload {
                left: 1.0,
                right: 155.0,
                stock: 50,
                is_tail: false,
                bbox: None,
            }],
            competing: vec![TierPayload {
                left: 1.0,
                right: 145.0,
                stock: 40,
                is_tail: false,
                bbox: None,
            }],
            is_live: true,
        };
        let plan = build_trade_plan(
            &book,
            "fast_undercut",
            200.0,
            "exalted",
            150.0,
            4.0,
            None,
            None,
        )
        .unwrap();
        assert_eq!(plan.verdict, "FLIP");
        assert_eq!(plan.whole_units, 1);
        assert!(plan.budget_profit_quote > 0.0);

        let no_budget = build_trade_plan(
            &book,
            "fast_undercut",
            50.0,
            "exalted",
            150.0,
            4.0,
            None,
            None,
        )
        .unwrap();
        assert_eq!(no_budget.verdict, "NO_BUDGET");
        assert_eq!(no_budget.whole_units, 0);
    }
}
