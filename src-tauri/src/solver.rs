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
        "exalted_orb" | "exalt" => 150,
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
fn size_whole_order_for_budget(have_per_want: f64, max_have: u64, cap_want: Option<u64>) -> (u64, u64) {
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
            size_whole_order_for_budget(maker_buy_hpw, budget_u64, None)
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

    // Build adjacency list keyed by normalized asset ID
    let mut adj: HashMap<String, Vec<usize>> = HashMap::new();
    for (idx, edge) in edges.iter().enumerate() {
        if edge.rate > 0.0 && edge.rate.is_finite() && edge.liquidity_from > 0.0 {
            adj.entry(norm_asset(&edge.from_asset)).or_default().push(idx);
        }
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
        if path.len() >= max_hops {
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
        let mut legs = Vec::with_capacity(cycle.len());
        let mut warnings = Vec::new();
        let mut total_gold = 0u64;
        let mut valid_chain = true;

        for &eidx in &cycle {
            let e = &edges[eidx];
            let next_qty = ((curr_qty as f64) * e.rate).floor() as u64;
            if next_qty == 0 {
                valid_chain = false;
                break;
            }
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
                have_qty: curr_qty,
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

        let input_qty = start_qty;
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
    fn live_book_detects_bait_wall_deep_queue_and_drift() {
        let book = LiveOrderBook {
            id: "div-ex-1".into(),
            timestamp_ms: 1_700_000_000_000,
            want_asset: "Divine Orb".into(),
            have_asset: "Exalted Orb".into(),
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
        assert!(maker.warnings.iter().any(|w| w.contains("Deep competing queue")));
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
}
