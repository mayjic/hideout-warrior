use std::path::PathBuf;

use hideout_warrior_lib::exchange_parser::{
    anchor_from_image, detect_alt_tooltip_overlap, detect_ihave_viewport, match_wallet_stack_count,
    merge_wallet_scan_frames, parse_exchange_frame, scan_i_have_picker, scan_i_have_picker_cards,
    scan_i_have_picker_cards_diagnostic, slot_buying_icon_rect, slot_cell_rect,
    slot_selling_icon_rect, wallet_templates_cover_all_digits, ParsedExchangeFrame, SlotStatus,
    WalletDigitTemplate,
};
use hideout_warrior_lib::icon_hash::{compute_phash_16x16, hamming_distance, IconHashRegistry};
use hideout_warrior_lib::ledger::LedgerEngine;
use hideout_warrior_lib::ocr_onnx::{
    parse_order_book, resolve_models_dir, DetectedBox, OcrEngine, TierPayload,
};
use hideout_warrior_lib::solver::{solve_live_book_pathways, LiveOrderBook};
use image::{GrayImage, Luma, RgbImage};

fn test_glyph(digit: u8) -> GrayImage {
    // 5x7 patterns distinct enough for deterministic NCC tests.
    let patterns: [[&str; 7]; 10] = [
        [
            " ### ", "#   #", "#   #", "#   #", "#   #", "#   #", " ### ",
        ],
        [
            "  #  ", " ##  ", "  #  ", "  #  ", "  #  ", "  #  ", " ### ",
        ],
        [
            " ### ", "#   #", "    #", "   # ", "  #  ", " #   ", "#####",
        ],
        [
            "#### ", "    #", "    #", " ### ", "    #", "    #", "#### ",
        ],
        [
            "   # ", "  ## ", " # # ", "#  # ", "#####", "   # ", "   # ",
        ],
        [
            "#####", "#    ", "#### ", "    #", "    #", "#   #", " ### ",
        ],
        [
            " ### ", "#    ", "#    ", "#### ", "#   #", "#   #", " ### ",
        ],
        [
            "#####", "    #", "   # ", "  #  ", " #   ", " #   ", " #   ",
        ],
        [
            " ### ", "#   #", "#   #", " ### ", "#   #", "#   #", " ### ",
        ],
        [
            " ### ", "#   #", "#   #", " ####", "    #", "    #", " ### ",
        ],
    ];
    let p = patterns[digit as usize];
    GrayImage::from_fn(5, 7, |x, y| {
        if p[y as usize].as_bytes()[x as usize] == b'#' {
            Luma([255])
        } else {
            Luma([0])
        }
    })
}

fn test_templates() -> Vec<WalletDigitTemplate> {
    (0..=9u8)
        .map(|digit| WalletDigitTemplate {
            digit,
            gray: test_glyph(digit),
        })
        .collect()
}

fn paste_glyph(crop: &mut RgbImage, glyph: &GrayImage, x0: u32, y0: u32) {
    for y in 0..glyph.height() {
        for x in 0..glyph.width() {
            let v = glyph.get_pixel(x, y).0[0];
            crop.put_pixel(x0 + x, y0 + y, image::Rgb([v, v, v]));
        }
    }
}

#[test]
fn wallet_template_ambiguous_near_tie_rejected() {
    let mut templates = test_templates();
    templates[2].gray = templates[1].gray.clone();
    let mut crop = RgbImage::from_pixel(12, 10, image::Rgb([0, 0, 0]));
    paste_glyph(&mut crop, &test_glyph(1), 2, 1);
    assert!(match_wallet_stack_count(&crop, &templates).is_none());
}

#[test]
fn wallet_template_multi_digit_ordered_left_to_right() {
    let templates = test_templates();
    let mut crop = RgbImage::from_pixel(17, 10, image::Rgb([0, 0, 0]));
    paste_glyph(&mut crop, &test_glyph(1), 2, 1);
    paste_glyph(&mut crop, &test_glyph(2), 9, 1);
    let m = match_wallet_stack_count(&crop, &templates).expect("two digit match");
    assert_eq!(m.digits, "12");
    assert_eq!(m.qty, 12);
}

#[test]
fn wallet_template_no_match_returns_none() {
    let templates = test_templates();
    let crop = RgbImage::from_pixel(12, 10, image::Rgb([0, 0, 0]));
    assert!(match_wallet_stack_count(&crop, &templates).is_none());
}

#[test]
fn wallet_template_incomplete_coverage_returns_none() {
    let mut templates = test_templates();
    templates.retain(|t| t.digit != 6);
    assert!(!wallet_templates_cover_all_digits(&templates));
    let mut crop = RgbImage::from_pixel(12, 10, image::Rgb([0, 0, 0]));
    paste_glyph(&mut crop, &test_glyph(3), 2, 1);
    assert!(match_wallet_stack_count(&crop, &templates).is_none());
}

fn load_fixture(name: &str) -> RgbImage {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let path = manifest
        .join("..")
        .join("tests")
        .join("fixtures")
        .join(name);
    image::open(&path)
        .unwrap_or_else(|e| panic!("Failed to load fixture {}: {}", path.display(), e))
        .to_rgb8()
}

fn build_registry_from_ce2(ce2: &RgbImage) -> IconHashRegistry {
    let mut reg = IconHashRegistry::new();
    let anchor = anchor_from_image(ce2);

    // Slot 0: Buying = Exalted Orb, Selling = Simulacrum Splinter
    let c0 = slot_cell_rect(anchor, 0);
    let ex_crop = slot_buying_icon_rect(c0).crop_from(ce2).unwrap();
    let sp_crop = slot_selling_icon_rect(c0).crop_from(ce2).unwrap();
    reg.learn_from_crop("exalted_orb", "Exalted Orb", &ex_crop);
    reg.learn_from_crop("simulacrum_splinter", "Simulacrum Splinter", &sp_crop);

    // Slot 6: Buying = Chaos Orb (greyscale 0 icon)
    let c6 = slot_cell_rect(anchor, 6);
    let ch_crop = slot_buying_icon_rect(c6).crop_from(ce2).unwrap();
    reg.learn_from_crop("chaos_orb", "Chaos Orb", &ch_crop);

    reg
}

/// Populates known CE2/CE3/CE4 order quantities onto structurally parsed slots
/// so ledger multiset-diffing can be verified deterministically even without ONNX models.
fn hydrate_ce2_slot_numbers(
    frame: &mut ParsedExchangeFrame,
    is_ce3_compacted: bool,
    is_ce4_half: bool,
) {
    // Ground-truth CE2 10-slot dataset:
    // (want_asset, have_asset, want_total, have_total, received_qty, leftover_qty, status)
    let mut truth: Vec<(&str, &str, u64, u64, u64, u64, SlotStatus)> = vec![
        (
            "exalted_orb",
            "simulacrum_splinter",
            160,
            297,
            10,
            279,
            SlotStatus::Completed,
        ), // 0
        (
            "exalted_orb",
            "simulacrum_splinter",
            160,
            297,
            54,
            197,
            SlotStatus::Completed,
        ), // 1
        (
            "exalted_orb",
            "simulacrum_splinter",
            160,
            297,
            82,
            147,
            SlotStatus::Completed,
        ), // 2
        (
            "exalted_orb",
            "simulacrum_splinter",
            160,
            297,
            10,
            279,
            SlotStatus::Completed,
        ), // 3
        (
            "exalted_orb",
            "simulacrum_splinter",
            160,
            297,
            20,
            261,
            SlotStatus::Completed,
        ), // 4
        (
            "exalted_orb",
            "simulacrum_splinter",
            160,
            297,
            96,
            123,
            SlotStatus::Completed,
        ), // 5
        ("chaos_orb", "exalted_orb", 1, 1, 0, 1, SlotStatus::Listed), // 6
        (
            "simulacrum_splinter",
            "exalted_orb",
            5,
            1,
            5,
            0,
            SlotStatus::Completed,
        ), // 7
        (
            "exalted_orb",
            "simulacrum_splinter",
            1,
            1,
            0,
            1,
            SlotStatus::Listed,
        ), // 8
        (
            "exalted_orb",
            "simulacrum_splinter",
            105,
            184,
            4,
            177,
            SlotStatus::Completed,
        ), // 9
    ];

    if is_ce3_compacted {
        truth.remove(0);
    } else if is_ce4_half {
        // Slot 0 Buying (10 Exalt) has been clicked/claimed -> 0 received shown, 279 leftover remains
        truth[0].4 = 0;
    }

    for (idx, item) in truth.iter().enumerate() {
        if let Some(slot) = frame.slots.get_mut(idx) {
            slot.want_asset = Some(item.0.to_string());
            slot.have_asset = Some(item.1.to_string());
            slot.want_total = Some(item.2);
            slot.have_total = Some(item.3);
            slot.received_qty = Some(item.4);
            slot.leftover_qty = Some(item.5);
            slot.status = item.6;
        }
    }
    if is_ce3_compacted {
        if let Some(last) = frame.slots.get_mut(9) {
            last.status = SlotStatus::Empty;
            last.want_asset = None;
            last.have_asset = None;
            last.want_total = None;
            last.have_total = None;
            last.received_qty = None;
            last.leftover_qty = None;
        }
    }
}

#[test]
fn scenario_ce1_empty_board_produces_zero_slots_and_no_ledger_mutation() {
    let ce1 = load_fixture("CE1.png");
    let reg = IconHashRegistry::new();
    let frame = parse_exchange_frame(&ce1, &reg, None);

    assert!(
        !frame.alt_tooltip_active,
        "CE1 should not trigger Alt tooltip"
    );
    assert_eq!(frame.active_slot_count, 0, "CE1 must have 0 active slots");
    assert!(frame.slots.iter().all(|s| s.status == SlotStatus::Empty));

    let mut ledger = LedgerEngine::new();
    let delta = ledger.apply_frame(&frame, 1_000);
    assert!(!delta.paused_for_alt_tooltip);
    assert!(delta.entries_added.is_empty());
}

#[test]
fn scenario_ce2_10_slots_icon_hashes_and_desaturation() {
    let ce2 = load_fixture("CE2.png");
    let reg = build_registry_from_ce2(&ce2);
    let frame = parse_exchange_frame(&ce2, &reg, None);

    assert!(!frame.alt_tooltip_active);
    assert_eq!(
        frame.active_slot_count, 10,
        "CE2 must detect all 10 active slots"
    );

    // Slot 0: both icons colorful (10 Exalt / 279 Splinter)
    assert!(!frame.slots[0].buying_desaturated);
    assert!(!frame.slots[0].selling_desaturated);
    assert_eq!(frame.slots[0].want_asset.as_deref(), Some("exalted_orb"));
    assert_eq!(
        frame.slots[0].have_asset.as_deref(),
        Some("simulacrum_splinter")
    );

    // Slot 6: 0 Chaos (greyscale) / 1 Exalt (colorful)
    assert!(
        frame.slots[6].buying_desaturated,
        "Slot 6 Buying (0 Chaos) must be desaturated"
    );
    assert!(!frame.slots[6].selling_desaturated);

    // Slot 7: 5 Splinter (colorful) / 0 Exalt (greyscale)
    assert!(!frame.slots[7].buying_desaturated);
    assert!(
        frame.slots[7].selling_desaturated,
        "Slot 7 Selling (0 Exalt) must be desaturated"
    );

    // Slot 8: 0 Exalt (greyscale) / 1 Splinter (colorful)
    assert!(
        frame.slots[8].buying_desaturated,
        "Slot 8 Buying (0 Exalt) must be desaturated"
    );
    assert!(!frame.slots[8].selling_desaturated);

    // Verify distinct currencies separate cleanly in 16x16 DCT pHash space
    let anchor = anchor_from_image(&ce2);
    let ex_h = compute_phash_16x16(
        &slot_buying_icon_rect(slot_cell_rect(anchor, 0))
            .crop_from(&ce2)
            .unwrap(),
    );
    let sp_h = compute_phash_16x16(
        &slot_selling_icon_rect(slot_cell_rect(anchor, 0))
            .crop_from(&ce2)
            .unwrap(),
    );
    let ch_h = compute_phash_16x16(
        &slot_buying_icon_rect(slot_cell_rect(anchor, 6))
            .crop_from(&ce2)
            .unwrap(),
    );
    assert!(hamming_distance(ex_h, sp_h) >= 12);
    assert!(hamming_distance(ex_h, ch_h) >= 12);
}

#[test]
fn scenario_ce2_to_ce3_slot_compaction_credits_only_claimed_slot() {
    let ce2 = load_fixture("CE2.png");
    let ce3 = load_fixture("CE3.png");
    let reg = build_registry_from_ce2(&ce2);

    let mut frame2 = parse_exchange_frame(&ce2, &reg, None);
    hydrate_ce2_slot_numbers(&mut frame2, false, false);

    let mut frame3 = parse_exchange_frame(&ce3, &reg, None);
    assert_eq!(
        frame3.active_slot_count, 9,
        "CE3 must have 9 active slots after claiming Slot #1"
    );
    hydrate_ce2_slot_numbers(&mut frame3, true, false);

    let mut ledger = LedgerEngine::new();
    ledger.seed_wallet_balances(vec![
        ("exalted_orb".into(), "Exalted Orb".into(), 50.0),
        (
            "simulacrum_splinter".into(),
            "Simulacrum Splinter".into(),
            100.0,
        ),
    ]);

    // First observation establishes baseline board (no spurious claim)
    let d_init = ledger.apply_frame(&frame2, 1_000);
    assert_eq!(d_init.claimed_orders, 0);

    // Transition CE2 -> CE3: Slot #1 (10 Ex / 279 Splinter) claimed; Slots #2..#10 compacted
    let d_claim = ledger.apply_frame(&frame3, 2_000);
    assert_eq!(
        d_claim.claimed_orders, 1,
        "Exactly 1 claimed order must be settled"
    );

    let ex_free = ledger.balance_of("exalted_orb").unwrap().free_qty;
    let sp_free = ledger.balance_of("simulacrum_splinter").unwrap().free_qty;
    assert!(
        (ex_free - 60.0).abs() < 1e-6,
        "Expected 50 + 10 = 60 Exalt, got {ex_free}"
    );
    assert!(
        (sp_free - 379.0).abs() < 1e-6,
        "Expected 100 + 279 = 379 Splinter, got {sp_free}"
    );
}

#[test]
fn scenario_ce2_to_ce4_to_ce3_two_step_half_claim() {
    let ce2 = load_fixture("CE2.png");
    let ce4 = load_fixture("CE4.png");
    let ce3 = load_fixture("CE3.png");
    let reg = build_registry_from_ce2(&ce2);

    let mut frame2 = parse_exchange_frame(&ce2, &reg, None);
    hydrate_ce2_slot_numbers(&mut frame2, false, false);

    let mut frame4 = parse_exchange_frame(&ce4, &reg, None);
    assert!(
        frame4.slots[0].buying_desaturated && !frame4.slots[0].selling_desaturated,
        "CE4 Slot #1 must show Buying desaturated (0) and Selling active (279)"
    );
    hydrate_ce2_slot_numbers(&mut frame4, false, true);

    let mut frame3 = parse_exchange_frame(&ce3, &reg, None);
    hydrate_ce2_slot_numbers(&mut frame3, true, false);

    let mut ledger = LedgerEngine::new();
    ledger.seed_wallet_balances(vec![
        ("exalted_orb".into(), "Exalted Orb".into(), 50.0),
        (
            "simulacrum_splinter".into(),
            "Simulacrum Splinter".into(),
            100.0,
        ),
    ]);

    ledger.apply_frame(&frame2, 1_000);

    // Step 1: User clicks Buying side (10 Exalt) -> CE4
    let d_half = ledger.apply_frame(&frame4, 2_000);
    assert_eq!(d_half.partial_claims, 1);
    assert!((ledger.balance_of("exalted_orb").unwrap().free_qty - 60.0).abs() < 1e-6);
    assert!((ledger.balance_of("simulacrum_splinter").unwrap().free_qty - 100.0).abs() < 1e-6);

    // Step 2: User clicks Selling refund (279 Splinter) -> slot clears & compacts to CE3
    let d_rest = ledger.apply_frame(&frame3, 3_000);
    assert_eq!(d_rest.claimed_orders, 1);
    // Exalted Orb must NOT be double-credited!
    assert!((ledger.balance_of("exalted_orb").unwrap().free_qty - 60.0).abs() < 1e-6);
    assert!((ledger.balance_of("simulacrum_splinter").unwrap().free_qty - 379.0).abs() < 1e-6);
}

#[test]
fn scenario_ce5_cancelled_order_detected_and_refunded() {
    let ce5 = load_fixture("CE5.png");
    let ce1 = load_fixture("CE1.png");
    let reg = IconHashRegistry::new();

    let mut frame5 = parse_exchange_frame(&ce5, &reg, None);
    assert_eq!(frame5.active_slot_count, 1);
    assert_eq!(
        frame5.slots[0].status,
        SlotStatus::Cancelled,
        "CE5 Slot #1 must classify as Cancelled"
    );

    // Hydrate the cancelled order from ratio.png: 1 Divine <-> 2 Exalt (2 Exalt locked)
    frame5.slots[0].want_asset = Some("divine_orb".into());
    frame5.slots[0].have_asset = Some("exalted_orb".into());
    frame5.slots[0].want_total = Some(1);
    frame5.slots[0].have_total = Some(2);
    frame5.slots[0].received_qty = Some(0);
    frame5.slots[0].leftover_qty = Some(2);

    let frame1 = parse_exchange_frame(&ce1, &reg, None);

    let mut ledger = LedgerEngine::new();
    ledger.seed_wallet_balances(vec![("exalted_orb".into(), "Exalted Orb".into(), 10.0)]);
    ledger.apply_frame(&frame5, 1_000);
    let d_clear = ledger.apply_frame(&frame1, 2_000);
    assert_eq!(d_clear.cancelled_refunds, 1);
    assert!((ledger.summary().realized_pnl_ex - 0.0).abs() < 1e-6);
}

#[test]
fn scenario_ratio_png_pauses_slot_diffing_and_solves_arbitrary_pairs() {
    let ratio = load_fixture("ratio.png");
    assert!(
        detect_alt_tooltip_overlap(&ratio),
        "ratio.png must trigger Alt tooltip overlap guard"
    );

    let reg = IconHashRegistry::new();
    let frame_ratio = parse_exchange_frame(&ratio, &reg, None);
    assert!(frame_ratio.alt_tooltip_active);

    let mut ledger = LedgerEngine::new();
    ledger.seed_wallet_balances(vec![
        ("orb_of_annulment".into(), "Orb of Annulment".into(), 20.0),
        ("vaal_orb".into(), "Vaal Orb".into(), 40.0),
    ]);
    let delta = ledger.apply_frame(&frame_ratio, 1_000);
    assert!(
        delta.paused_for_alt_tooltip,
        "Ledger must pause when Alt tooltip is open"
    );
    assert!(delta.entries_added.is_empty());

    // Solve pathways for both ratio.png Divine/Exalt and non-anchor Annul/Vaal
    let book = LiveOrderBook {
        id: "ratio-div-ex".into(),
        timestamp_ms: 1_000,
        want_asset: "divine_orb".into(),
        have_asset: "exalted_orb".into(),
        want_name: None,
        have_name: None,
        want_icon_url: None,
        have_icon_url: None,
        market_ratio: 108.80,
        available: vec![
            TierPayload {
                left: 1.0,
                right: 108.80,
                stock: 20,
                is_tail: false,
                bbox: None,
            },
            TierPayload {
                left: 1.0,
                right: 109.00,
                stock: 98,
                is_tail: false,
                bbox: None,
            },
        ],
        competing: vec![
            TierPayload {
                left: 1.0,
                right: 108.50,
                stock: 434,
                is_tail: false,
                bbox: None,
            },
            TierPayload {
                left: 1.0,
                right: 108.00,
                stock: 3888,
                is_tail: false,
                bbox: None,
            },
        ],
        is_live: true,
    };
    let pathways = solve_live_book_pathways(&book, 220.0, Some(109.5));
    assert!(
        !pathways.is_empty(),
        "Solver must produce Taker/Maker pathways"
    );
    assert!(pathways.iter().any(|p| p.mode == "TAKER"));
    assert!(pathways.iter().any(|p| p.mode == "MAKER"));
}

#[test]
fn scenario_ihave_jpg_parses_owned_cards() {
    let img = load_fixture("ihave.jpg");
    assert_eq!(img.width(), 2560);
    assert_eq!(img.height(), 1440);

    // Without OCR models, empty registry returns gracefully without panicking.
    let no_ocr = scan_i_have_picker(&img, &IconHashRegistry::new(), None);
    assert!(no_ocr.is_empty());

    if let Ok(dir) = resolve_models_dir("") {
        if let Ok(mut eng) = OcrEngine::load(&dir) {
            let candidates = scan_i_have_picker(&img, &IconHashRegistry::new(), Some(&mut eng));
            for c in &candidates {
                eprintln!(
                    "ihave card: {} ({}) = {}",
                    c.display_name, c.asset_id, c.detected_qty
                );
            }
            assert!(
                candidates.len() >= 10,
                "Expected >= 10 owned currency cards from ihave.jpg, got {}",
                candidates.len()
            );
            let ex = candidates.iter().find(|c| c.asset_id == "exalted_orb");
            assert!(ex.is_some(), "Expected exalted_orb in ihave.jpg candidates");
            assert_eq!(ex.unwrap().detected_qty, 25);

            let ch = candidates.iter().find(|c| c.asset_id == "chaos_orb");
            assert!(ch.is_some(), "Expected chaos_orb in ihave.jpg candidates");
            assert_eq!(ch.unwrap().detected_qty, 208);

            let aug = candidates
                .iter()
                .find(|c| c.asset_id == "orb_of_augmentation");
            assert!(
                aug.is_some(),
                "Expected orb_of_augmentation in ihave.jpg candidates"
            );
            assert_eq!(aug.unwrap().detected_qty, 2);

            let vaal = candidates.iter().find(|c| c.asset_id == "vaal_orb");
            assert!(vaal.is_some(), "Expected vaal_orb in ihave.jpg candidates");
            assert!(vaal.unwrap().detected_qty >= 1);

            let gcp = candidates
                .iter()
                .find(|c| c.asset_id == "gemcutter_s_prism");
            assert!(
                gcp.is_some(),
                "Expected gemcutter_s_prism in ihave.jpg candidates"
            );
            assert_eq!(gcp.unwrap().detected_qty, 19);

            let alch = candidates.iter().find(|c| c.asset_id == "orb_of_alchemy");
            assert!(
                alch.is_some(),
                "Expected orb_of_alchemy in ihave.jpg candidates"
            );
            assert_eq!(alch.unwrap().detected_qty, 13);

            let scroll = candidates
                .iter()
                .find(|c| c.asset_id == "scroll_of_wisdom" || c.asset_id == "scrollofwisdom");
            assert!(
                scroll.is_some(),
                "Expected scroll_of_wisdom in ihave.jpg candidates"
            );
            assert_eq!(scroll.unwrap().detected_qty, 135);
        }
    }
}

fn score_production_wallet(
    label: &str,
    img: &RgbImage,
    expected: &[(String, u64)],
    engine: &mut OcrEngine,
) -> (usize, usize) {
    let candidates = scan_i_have_picker(img, &IconHashRegistry::new(), Some(engine));
    let mut exp_map: std::collections::BTreeMap<&str, u64> = std::collections::BTreeMap::new();
    for (name, qty) in expected {
        exp_map.insert(name.as_str(), *qty);
    }
    let mut exact = 0usize;
    let mut misses: Vec<String> = Vec::new();
    let mut seen: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    for c in &candidates {
        let key = norm_wallet_name(&c.display_name);
        if let Some(&want) = exp_map.get(key.as_str()) {
            seen.insert(key);
            if c.detected_qty == want {
                exact += 1;
            } else {
                misses.push(format!(
                    "{} got {} want {} (conf {:.2})",
                    c.display_name, c.detected_qty, want, c.confidence
                ));
            }
        } else {
            misses.push(format!(
                "EXTRA {} = {} (conf {:.2})",
                c.display_name, c.detected_qty, c.confidence
            ));
        }
    }
    for (name, want) in expected {
        if !seen.contains(name) {
            misses.push(format!("MISSING {name} (want {want})"));
        }
    }
    eprintln!(
        "=== {label}: exact {exact}/{} (detected {}) ===",
        expected.len(),
        candidates.len()
    );
    for m in misses {
        eprintln!("  {m}");
    }
    (exact, expected.len())
}

#[test]
fn scenario_wallet_and_ratio_fixtures_end_to_end() {
    let Ok(dir) = resolve_models_dir("") else {
        eprintln!("skipping live OCR end-to-end test: models not found");
        return;
    };
    let Ok(mut engine) = OcrEngine::load(&dir) else {
        eprintln!("skipping live OCR end-to-end test: failed to load models");
        return;
    };

    // 1. ihave.jpg (2560x1440 baseline)
    let ihave = load_fixture("ihave.jpg");
    let ihave_exp = wallet_expected_cards();
    let (ih_exact, ih_total) =
        score_production_wallet("ihave.jpg", &ihave, &ihave_exp, &mut engine);
    assert!(
        ih_exact >= 22,
        "ihave.jpg exact matches {ih_exact}/{ih_total} below target 22"
    );

    // 2. ihave1.png (1536x864 held-out with Essences)
    let ihave1 = load_fixture("ihave1.png");
    let ihave1_exp = wallet_manifest_cards("ihave1.expected.json", "ihave1.png");
    let (ih1_exact, ih1_total) =
        score_production_wallet("ihave1.png [held-out]", &ihave1, &ihave1_exp, &mut engine);
    assert!(
        ih1_exact >= 23,
        "ihave1.png exact matches {ih1_exact}/{ih1_total} below target 23"
    );

    // 3. ihave2.png (1242x1145 cropped modal with centered 1- and 2-card rows)
    let ihave2 = load_fixture("ihave2.png");
    let ihave2_exp = wallet_csv_cards("ihave2.csv");
    let (ih2_exact, ih2_total) = score_production_wallet(
        "ihave2.png [cropped/centered]",
        &ihave2,
        &ihave2_exp,
        &mut engine,
    );
    assert!(
        ih2_exact >= 28,
        "ihave2.png exact matches {ih2_exact}/{ih2_total} below target 28"
    );

    // 4. CE2.png live OCR slot parsing (0-DBNet batched fast path)
    let ce2 = load_fixture("CE2.png");
    let reg = build_registry_from_ce2(&ce2);
    let ce2_frame = parse_exchange_frame(&ce2, &reg, Some(&mut engine));
    assert_eq!(
        ce2_frame.active_slot_count, 10,
        "CE2 live OCR must detect 10 active slots"
    );
    let slot0 = &ce2_frame.slots[0];
    assert_eq!(slot0.want_total, Some(160), "CE2 slot 0 want_total");
    assert_eq!(slot0.have_total, Some(297), "CE2 slot 0 have_total");

    // 5. ratio.png Alt tooltip live OCR
    let ratio = load_fixture("ratio.png");
    let tooltip = image::imageops::crop_imm(&ratio, 480, 158, 835 - 480, 818 - 158).to_image();
    let boxes = engine.scan_rgb(&tooltip, 1.0).expect("ratio tooltip scan");
    let book = parse_order_book(&boxes);
    let avail = book.available.first().expect("ratio first available row");
    let comp = book.competing.first().expect("ratio first competing row");
    assert!(
        (avail.left - 1.0).abs() < 1e-6 && (avail.right - 108.80).abs() < 1e-6 && avail.stock == 20
    );
    assert!(
        (comp.left - 1.0).abs() < 1e-6 && (comp.right - 108.50).abs() < 1e-6 && comp.stock == 434
    );
}

#[cfg(feature = "embed-models")]
#[test]
fn scenario_embedded_exchange_captures() {
    use hideout_warrior_lib::exchange_parser::{
        alt_tooltip_rect, find_exchange_panel, top_have_rect, top_want_rect,
    };
    use SlotStatus::{Cancelled, Completed};

    let mut engine = OcrEngine::load_embedded().expect("embedded OCR model");
    let registry = build_registry_from_ce2(&load_fixture("CE2.png"));
    for (name, want, have, available, competing) in [
        (
            "ratio.png",
            "Divine Orb",
            "Exalted Orb",
            (1.0, 108.8, 20),
            (1.0, 108.5, 434),
        ),
        (
            "new_ratio.png",
            "Exalted Orb",
            "Divine Orb",
            (310.0, 1.0, 1240),
            (318.0, 1.0, 4),
        ),
    ] {
        let img = load_fixture(name);
        let anchor = if name == "new_ratio.png" {
            find_exchange_panel(&img).expect("full client panel")
        } else {
            anchor_from_image(&img)
        };
        assert!(detect_alt_tooltip_overlap(&img), "{name}");
        for (rect, label) in [(top_want_rect(anchor), want), (top_have_rect(anchor), have)] {
            let crop = rect.crop_from(&img).expect("currency label crop");
            assert_eq!(engine.scan_label(&crop).as_deref(), Some(label), "{name}");
        }
        let crop = alt_tooltip_rect(anchor)
            .crop_from(&img)
            .expect("tooltip crop");
        let book = parse_order_book(&engine.scan_rgb(&crop, 1.0).expect("tooltip OCR"));
        for (rows, expected) in [(&book.available, available), (&book.competing, competing)] {
            assert_eq!(rows.len(), 6, "{name}");
            let first = &rows[0];
            assert_eq!((first.left, first.right, first.stock), expected, "{name}");
            assert!(rows[5].is_tail, "{name}");
        }
        if name == "new_ratio.png" {
            let quantities =
                |rows: &[TierPayload]| rows.iter().map(|row| row.stock).collect::<Vec<_>>();
            assert_eq!(
                quantities(&book.available),
                [1240, 927, 306, 915, 604, 298951]
            );
            assert_eq!(quantities(&book.competing), [4, 88, 162, 46, 27, 1209]);
        }
    }

    for (name, active, first) in [
        ("CE1.png", 0, None),
        ("CE2.png", 10, Some((Completed, 160, 297, 10, 279))),
        ("CE3.png", 9, Some((Completed, 160, 297, 54, 197))),
        ("CE4.png", 10, Some((Completed, 160, 297, 0, 279))),
        ("CE5.png", 1, Some((Cancelled, 1, 2, 0, 1))),
        ("CE1-N.jpg", 10, Some((Completed, 10, 19, 7, 6))),
        ("CE2-N.jpg", 9, Some((Completed, 10, 19, 10, 0))),
    ] {
        let img = load_fixture(name);
        let start = std::time::Instant::now();
        let frame = parse_exchange_frame(&img, &registry, Some(&mut engine));
        eprintln!("{name} OCR and parsing: {:?}", start.elapsed());
        assert!(!frame.alt_tooltip_active, "{name}");
        assert_eq!(frame.active_slot_count, active, "{name}");
        if let Some((status, want, have, received, leftover)) = first {
            let slot = &frame.slots[0];
            assert_eq!(slot.status, status, "{name}");
            assert_eq!(slot.want_total, Some(want), "{name}");
            assert_eq!(slot.have_total, Some(have), "{name}");
            assert_eq!(slot.received_qty, Some(received), "{name}");
            assert_eq!(slot.leftover_qty, Some(leftover), "{name}");
        }
        if name.ends_with("-N.jpg") {
            let completed = if name == "CE1-N.jpg" { 5 } else { 4 };
            assert_eq!(frame.top_want_name.as_deref(), Some("Armourer's Scrap"));
            assert_eq!(frame.top_have_name.as_deref(), Some("Exalted Orb"));
            for slot in &frame.slots[..completed] {
                assert_eq!(slot.status, Completed);
            }
            for slot in &frame.slots[completed..active] {
                assert_eq!(slot.status, SlotStatus::Listed);
                assert_eq!((slot.want_total, slot.have_total), (Some(10), Some(17)));
            }
        }
    }

    for name in [
        "ihave.jpg",
        "ihave1.png",
        "ihave2.png",
        "ihave3.png",
        "ihave4.jpg",
        "ihave5.jpg",
        "ihave6.jpg",
        "ihave7.jpg",
        "ihave8.jpg",
        "ihave9.jpg",
    ] {
        let img = load_fixture(name);
        let cards = scan_i_have_picker(&img, &IconHashRegistry::new(), Some(&mut engine));
        eprintln!("{name}: {} wallet candidates", cards.len());
    }
}

#[test]
fn scenario_exchange_panel_geometry() {
    use hideout_warrior_lib::exchange_parser::find_exchange_panel;
    use image::imageops::{replace, resize, FilterType};

    let mut full = load_fixture("CE1-N.jpg");
    let iterations = 30;
    let started = std::time::Instant::now();
    for _ in 0..iterations {
        assert!(find_exchange_panel(std::hint::black_box(&full)).is_some());
    }
    eprintln!(
        "Full client panel probe: {:?} per frame",
        started.elapsed() / iterations
    );

    let panel = image::imageops::crop_imm(&full, 314, 146, 1044, 1142).to_image();
    let centered = resize(&panel, 783, 857, FilterType::Triangle);
    let mut client = RgbImage::new(1920, 1080);
    replace(&mut client, &centered, 565, 105);
    let anchor = find_exchange_panel(&client).expect("resized centered panel");
    assert!((anchor.x - 565).abs() <= 12, "{anchor:?}");
    assert!((anchor.y - 105).abs() <= 12, "{anchor:?}");
    assert!((anchor.w - 783).abs() <= 12, "{anchor:?}");
    assert!(!detect_alt_tooltip_overlap(&client));

    replace(&mut full, &RgbImage::new(1052, 1150), 309, 145);
    assert!(find_exchange_panel(&full).is_none(), "inventory alone");
    assert!(!anchor_from_image(&full).is_valid(), "inventory alone");
}

#[test]
fn scenario_new_test_1080p_multi_position_and_scroll() {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let dir_path = manifest
        .join("..")
        .join("tests")
        .join("fixtures")
        .join("NEW_TEST");
    if !dir_path.is_dir() {
        eprintln!(
            "skipping NEW_TEST 1080p scenario: {} not found",
            dir_path.display()
        );
        return;
    }
    let Ok(models_dir) = resolve_models_dir("") else {
        eprintln!("skipping NEW_TEST 1080p scenario: models not found");
        return;
    };
    let Ok(mut engine) = OcrEngine::load(&models_dir) else {
        eprintln!("skipping NEW_TEST 1080p scenario: failed to load models");
        return;
    };

    let mut files: Vec<PathBuf> = std::fs::read_dir(&dir_path)
        .expect("read NEW_TEST dir")
        .filter_map(|e| e.ok().map(|x| x.path()))
        .filter(|p| {
            p.extension()
                .and_then(|s| s.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("png"))
        })
        .collect();
    files.sort();
    assert_eq!(files.len(), 10, "expected 10 screenshots in NEW_TEST");

    let reg = IconHashRegistry::new();
    let mut frames = Vec::with_capacity(files.len());
    let mut by_name: std::collections::BTreeMap<
        String,
        Vec<hideout_warrior_lib::exchange_parser::WalletSeedCandidate>,
    > = std::collections::BTreeMap::new();

    for (idx, path) in files.iter().enumerate() {
        let fname = path.file_name().unwrap().to_string_lossy().to_string();
        let img = image::open(path)
            .unwrap_or_else(|e| panic!("open {fname}: {e}"))
            .to_rgb8();
        let vp = detect_ihave_viewport(&img);
        eprintln!(
            "=== NEW_TEST[{idx}] {fname}: vp=({}, {}, {}, {}) ===",
            vp.x, vp.y, vp.w, vp.h
        );
        if idx < 5 {
            assert!(
                (690..=720).contains(&vp.x) && (685..=715).contains(&vp.w),
                "{fname} centered viewport out of range: {:?}",
                vp
            );
        } else {
            assert!(
                (358..=388).contains(&vp.x) && (685..=715).contains(&vp.w),
                "{fname} left-shifted viewport out of range: {:?}",
                vp
            );
        }
        let cards = scan_i_have_picker(&img, &reg, Some(&mut engine));
        eprintln!("  detected {} cards:", cards.len());
        for c in &cards {
            eprintln!(
                "    {} = {} (conf {:.2})",
                c.display_name, c.detected_qty, c.confidence
            );
        }
        by_name.insert(fname, cards.clone());
        frames.push(cards);
    }

    let find_qty = |fname_sub: &str, item: &str| -> Option<u64> {
        by_name
            .iter()
            .find(|(k, _)| k.contains(fname_sub))
            .and_then(|(_, cards)| {
                cards
                    .iter()
                    .find(|c| c.display_name == item)
                    .map(|c| c.detected_qty)
            })
    };

    // 1. Core currency counts on both centered (8_25_32) and left-shifted (8_25_47) captures.
    let core_expected = [
        ("Orb of Augmentation", 71),
        ("Orb of Transmutation", 68),
        ("Greater Orb of Augmentation", 38),
        ("Greater Orb of Transmutation", 36),
        ("Regal Orb", 26),
        ("Exalted Orb", 10),
        ("Chaos Orb", 17),
        ("Orb of Alchemy", 14),
        ("Artificer's Orb", 17),
        ("Lesser Jeweller's Orb", 25),
        ("Armourer's Scrap", 12),
        ("Blacksmith's Whetstone", 24),
        ("Arcanist's Etcher", 28),
        ("Scroll of Wisdom", 123),
    ];
    for frame_key in ["8_25_32", "8_25_47"] {
        for &(name, want) in &core_expected {
            assert_eq!(
                find_qty(frame_key, name),
                Some(want),
                "{frame_key} expected {name} = {want}"
            );
        }
    }

    // 2. 4-digit stack count on both centered (8_25_39) and left-shifted (8_25_52).
    assert_eq!(
        find_qty("8_25_39", "Verisium"),
        Some(2443),
        "8_25_39 Verisium = 2443"
    );
    assert_eq!(
        find_qty("8_25_52", "Verisium"),
        Some(2443),
        "8_25_52 Verisium = 2443"
    );
    assert_eq!(
        find_qty("8_25_48", "Greater Essence of Abrasion"),
        Some(3),
        "8_25_48 Greater Essence of Abrasion = 3"
    );
    assert_eq!(
        find_qty("8_25_48", "Greater Essence of Thawing"),
        Some(3),
        "8_25_48 Greater Essence of Thawing = 3"
    );
    assert_eq!(
        find_qty("8_25_39", "Crimson Iron"),
        Some(4),
        "8_25_39 Crimson Iron = 4"
    );

    // 3. Merged scroll inventory (leveled & new-patch items).
    let merged = merge_wallet_scan_frames(&frames);
    let merged_qty = |name: &str| -> Option<u64> {
        merged
            .iter()
            .find(|c| c.display_name == name)
            .map(|c| c.detected_qty)
    };
    let merged_expected = [
        ("Uncut Skill Gem (Level 18)", 19),
        ("Uncut Support Gem (Level 5)", 11),
        ("Expedition Logbook", 4),
        ("Exceptional Verisium", 5),
        ("Swift Alloy", 2),
        ("Greater Glacial Rune", 10),
        ("Breach Splinter", 13),
        ("Diluted Liquid Ire", 3),
        ("Crimson Iron", 4),
        ("Scarlet Hide", 5),
        ("Daresso's Passion", 1),
    ];
    for &(name, want) in &merged_expected {
        assert_eq!(
            merged_qty(name),
            Some(want),
            "merged expected {name} = {want}"
        );
    }

    // 4. Scroll-edge clipped cards must not be emitted as truncated artifacts.
    assert!(
        !by_name
            .iter()
            .find(|(k, _)| k.contains("8_25_49"))
            .unwrap()
            .1
            .iter()
            .any(|c| c.display_name.eq_ignore_ascii_case("Sovereign")
                || c.display_name.eq_ignore_ascii_case("WardingRuneof")),
        "8_25_49 must not emit clipped 'Sovereign' or 'WardingRuneof' cards"
    );
    for clipped_name in ["Omen of Refreshment", "Omen of Bartering"] {
        assert!(
            find_qty("8_25_50", clipped_name).is_none(),
            "8_25_50 must not emit top-clipped '{clipped_name}'"
        );
    }
    assert!(
        !by_name
            .iter()
            .find(|(k, _)| k.contains("8_25_36"))
            .unwrap()
            .1
            .iter()
            .any(|c| c.display_name.eq_ignore_ascii_case("Greater Inspiration")),
        "8_25_36 must not emit bottom-clipped 'Greater Inspiration' card"
    );
}

fn norm_wallet_name(name: &str) -> String {
    name.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

fn wallet_expected_cards() -> Vec<(String, u64)> {
    wallet_csv_cards("ihave.csv")
}

/// CSV expectation manifests as (normalized name, amount) pairs. This measures card accuracy,
/// not per-line accuracy.
fn wallet_csv_cards(file_name: &str) -> Vec<(String, u64)> {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let path = manifest
        .join("..")
        .join("tests")
        .join("fixtures")
        .join(file_name);
    let raw = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("Failed to read {}: {}", path.display(), e));
    let mut lines = raw.lines().filter(|l| !l.trim().is_empty());
    assert_eq!(
        lines.next().map(str::trim),
        Some("index,name,amount"),
        "{}: unexpected header",
        path.display()
    );
    let mut seen = std::collections::BTreeSet::new();
    lines
        .map(|line| {
            let mut parts = line.split(',');
            let index = parts.next().unwrap_or("").trim();
            let name = parts.next().unwrap_or("").trim();
            let amount = parts.next().unwrap_or("").trim();
            assert!(index.parse::<usize>().is_ok(), "bad index in {line:?}");
            assert!(!name.is_empty(), "empty name in {line:?}");
            let qty: u64 = amount
                .parse()
                .unwrap_or_else(|_| panic!("bad amount in {line:?}"));
            assert!(qty > 0, "non-positive amount in {line:?}");
            let norm = norm_wallet_name(name);
            assert!(!norm.is_empty(), "empty normalized name in {line:?}");
            assert!(
                seen.insert(norm.clone()),
                "duplicate card {name} in {}",
                path.display()
            );
            (norm, qty)
        })
        .collect()
}

fn wallet_manifest_cards(file_name: &str, expected_image: &str) -> Vec<(String, u64)> {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let path = manifest
        .join("..")
        .join("tests")
        .join("fixtures")
        .join(file_name);
    let raw = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("Failed to read {}: {}", path.display(), e));
    let value: serde_json::Value = serde_json::from_str(&raw)
        .unwrap_or_else(|e| panic!("Bad JSON in {}: {}", path.display(), e));
    assert_eq!(
        value.get("reviewed").and_then(|v| v.as_bool()),
        Some(true),
        "{} must be marked reviewed",
        path.display()
    );
    assert_eq!(
        value.get("image").and_then(|v| v.as_str()),
        Some(expected_image),
        "{} image field must match requested fixture",
        path.display()
    );
    let cards = value
        .get("cards")
        .and_then(|v| v.as_array())
        .unwrap_or_else(|| panic!("{} missing cards array", path.display()));
    let mut out = Vec::with_capacity(cards.len());
    let mut seen = std::collections::BTreeSet::new();
    for card in cards {
        let name = card
            .get("name")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| panic!("{} has empty/non-string name", path.display()));
        let amount = card
            .get("amount")
            .and_then(|v| v.as_u64())
            .filter(|amount| *amount > 0)
            .unwrap_or_else(|| panic!("{} has invalid amount for {name}", path.display()));
        let norm = norm_wallet_name(name);
        assert!(
            seen.insert(norm.clone()),
            "{} duplicate card {name}",
            path.display()
        );
        out.push((norm, amount));
    }
    out
}

fn wallet_template_manifest() -> (Vec<WalletDigitTemplate>, Vec<u8>) {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let path = manifest
        .join("..")
        .join("tests")
        .join("fixtures")
        .join("ihave2.templates.json");
    let raw = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("Failed to read {}: {}", path.display(), e));
    let value: serde_json::Value = serde_json::from_str(&raw)
        .unwrap_or_else(|e| panic!("Bad JSON in {}: {}", path.display(), e));
    assert_eq!(
        value.get("image").and_then(|v| v.as_str()),
        Some("ihave2.png"),
        "{} image field must reference ihave2.png",
        path.display()
    );
    let declared_sources: std::collections::BTreeSet<String> = value
        .get("sources")
        .and_then(|v| v.as_array())
        .unwrap_or_else(|| panic!("{} missing sources array", path.display()))
        .iter()
        .map(|v| v.as_str().expect("source string").to_string())
        .collect();
    assert!(
        !declared_sources.contains("ihave1.png"),
        "held-out image in template sources"
    );
    let mut sources: std::collections::BTreeMap<String, RgbImage> =
        std::collections::BTreeMap::new();
    let mut templates = Vec::new();
    let mut covered = std::collections::BTreeSet::new();
    for item in value
        .get("templates")
        .and_then(|v| v.as_array())
        .unwrap_or_else(|| panic!("{} missing templates array", path.display()))
    {
        let digit = item
            .get("digit")
            .and_then(|v| v.as_u64())
            .filter(|d| *d <= 9)
            .expect("template digit 0..=9") as u8;
        let x = item.get("x").and_then(|v| v.as_u64()).expect("template x") as u32;
        let y = item.get("y").and_then(|v| v.as_u64()).expect("template y") as u32;
        let w = item.get("w").and_then(|v| v.as_u64()).expect("template w") as u32;
        let h = item.get("h").and_then(|v| v.as_u64()).expect("template h") as u32;
        let source_image = item
            .get("image")
            .and_then(|v| v.as_str())
            .unwrap_or("ihave2.png");
        assert!(
            declared_sources.contains(source_image),
            "template source {source_image} must be declared in sources"
        );
        if !sources.contains_key(source_image) {
            sources.insert(source_image.to_string(), load_fixture(source_image));
        }
        let src = sources.get(source_image).expect("template source image");
        assert!(
            x + w <= src.width() && y + h <= src.height(),
            "template outside source"
        );
        let mut gray = GrayImage::new(w, h);
        for gy in 0..h {
            for gx in 0..w {
                let [r, g, b] = src.get_pixel(x + gx, y + gy).0;
                let luma = (0.299 * r as f32 + 0.587 * g as f32 + 0.114 * b as f32).round() as u8;
                gray.put_pixel(gx, gy, Luma([luma]));
            }
        }
        assert!(covered.insert(digit), "duplicate template digit {digit}");
        templates.push(WalletDigitTemplate { digit, gray });
    }
    let missing: Vec<u8> = (0..=9u8).filter(|d| !covered.contains(d)).collect();
    (templates, missing)
}

fn score_wallet_image(
    label: &str,
    img: &RgbImage,
    expected: &[(String, u64)],
    engine: &mut OcrEngine,
    templates: &[WalletDigitTemplate],
) -> serde_json::Value {
    let diagnostics = scan_i_have_picker_cards_diagnostic(img, engine, templates);
    let template_available = wallet_templates_cover_all_digits(templates);
    let mut expected_map: std::collections::BTreeMap<String, (u64, bool)> =
        std::collections::BTreeMap::new();
    for (name, qty) in expected {
        expected_map.insert(name.clone(), (*qty, false));
    }
    let mut ctc_correct = 0usize;
    let mut ctc_incorrect_nonempty = 0usize;
    let mut ctc_missed = 0usize;
    let mut template_correct = 0usize;
    let mut template_incorrect_nonempty = 0usize;
    let mut template_missed = 0usize;
    let mut template_unscorable = 0usize;
    let mut extra = 0usize;
    let mut rows = Vec::new();

    for card in &diagnostics {
        let name = norm_wallet_name(&card.display_name);
        let expected_for_name = expected_map.get_mut(&name).and_then(|(qty, consumed)| {
            if *consumed {
                None
            } else {
                *consumed = true;
                Some(*qty)
            }
        });
        let ctc_qty = card.ctc_qty;
        let ctc_exact = expected_for_name.is_some_and(|q| ctc_qty == Some(q));
        if expected_for_name.is_some() {
            match ctc_qty {
                Some(_) if ctc_exact => ctc_correct += 1,
                Some(_) => ctc_incorrect_nonempty += 1,
                None => ctc_missed += 1,
            }
        } else {
            extra += 1;
        }
        let template_exact = expected_for_name.is_some_and(|q| card.template_qty == Some(q));
        if expected_for_name.is_some() {
            if !template_available || !card.roi_present {
                template_unscorable += 1;
            } else {
                match card.template_qty {
                    Some(_) if template_exact => template_correct += 1,
                    Some(_) => template_incorrect_nonempty += 1,
                    None => template_missed += 1,
                }
            }
        }
        rows.push(serde_json::json!({
            "name": card.display_name,
            "expected": expected_for_name,
            "ctcQty": card.ctc_qty,
            "fallbackDetectedQty": card.detected_qty,
            "confidence": card.confidence,
            "ctcExact": ctc_exact,
            "templateQty": card.template_qty,
            "templateDigits": card.template_digits,
            "templateConfidence": card.template_confidence,
            "templateExact": if template_available && card.roi_present { Some(template_exact) } else { None },
            "roiPresent": card.roi_present,
            "unscorable": !template_available || !card.roi_present,
        }));
    }
    let missed = expected_map
        .values()
        .filter(|(_, consumed)| !*consumed)
        .count();
    let prod_cards = scan_i_have_picker(img, &IconHashRegistry::new(), Some(engine));
    let mut hybrid_exp: std::collections::BTreeMap<String, (u64, bool)> =
        std::collections::BTreeMap::new();
    for (name, qty) in expected {
        hybrid_exp.insert(name.clone(), (*qty, false));
    }
    let mut hybrid_correct = 0usize;
    for card in &prod_cards {
        let key = norm_wallet_name(&card.display_name);
        if let Some((want, consumed)) = hybrid_exp.get_mut(&key) {
            if !*consumed {
                *consumed = true;
                if card.detected_qty == *want {
                    hybrid_correct += 1;
                }
            }
        }
    }
    eprintln!(
        "--- {label}: expected {} detected {} (hybrid {hybrid_correct}/{}) ---",
        expected.len(),
        diagnostics.len(),
        expected.len()
    );
    for row in &rows {
        eprintln!(
            "  {} exp {:?} ctc {:?} det {} conf {:.2} | tpl {:?} digits {:?} tconf {:?} exact {:?}",
            row["name"],
            row["expected"],
            row["ctcQty"],
            row["fallbackDetectedQty"],
            row["confidence"],
            row["templateQty"],
            row["templateDigits"],
            row["templateConfidence"],
            row["templateExact"]
        );
    }
    serde_json::json!({
        "label": label,
        "expected": expected.len(),
        "detected": diagnostics.len(),
        "ctcCorrect": ctc_correct,
        "ctcIncorrectNonempty": ctc_incorrect_nonempty,
        "ctcMissed": ctc_missed,
        "missed": missed,
        "extra": extra,
        "templateAvailable": template_available,
        "templateCorrect": if template_available { Some(template_correct) } else { None },
        "templateIncorrectNonempty": if template_available { Some(template_incorrect_nonempty) } else { None },
        "templateMissed": if template_available { Some(template_missed) } else { None },
        "templateUnscorable": template_unscorable,
        "hybridCorrect": hybrid_correct,
        "unscorable": template_unscorable,
        "rows": rows,
    })
}

fn median_ms(run: &mut dyn FnMut()) -> f64 {
    run(); // warm once, untimed
    let mut samples = [0.0f64; 3];
    for sample in samples.iter_mut() {
        let started = std::time::Instant::now();
        run();
        *sample = started.elapsed().as_secs_f64() * 1000.0;
    }
    samples.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    samples[1]
}

#[cfg(windows)]
fn peak_working_set_bytes() -> Option<u64> {
    use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    use windows::Win32::System::Threading::GetCurrentProcess;
    unsafe {
        let mut counters = PROCESS_MEMORY_COUNTERS::default();
        counters.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, counters.cb).ok()?;
        Some(counters.PeakWorkingSetSize as u64)
    }
}

#[cfg(not(windows))]
fn peak_working_set_bytes() -> Option<u64> {
    None
}

fn run_ocr_benchmark(
    engine: &mut OcrEngine,
    bundle_label: &str,
    bundle_bytes: u64,
) -> serde_json::Value {
    // --- wallet images: baseline CTC and diagnostic template matching ---
    let (templates, missing_digits) = wallet_template_manifest();
    let template_available = wallet_templates_cover_all_digits(&templates);
    eprintln!(
        "template coverage: {} (missing {:?})",
        if template_available {
            "complete"
        } else {
            "incomplete"
        },
        missing_digits
    );
    let ihave = load_fixture("ihave.jpg");
    let ihave_expected = wallet_expected_cards();
    let ihave_score = score_wallet_image(
        "ihave.jpg [original baseline]",
        &ihave,
        &ihave_expected,
        engine,
        &templates,
    );
    let ihave1 = load_fixture("ihave1.png");
    let ihave1_expected = wallet_manifest_cards("ihave1.expected.json", "ihave1.png");
    let ihave1_score = score_wallet_image(
        "ihave1.png [held-out]",
        &ihave1,
        &ihave1_expected,
        engine,
        &templates,
    );
    let ihave2 = load_fixture("ihave2.png");
    let ihave2_expected = wallet_csv_cards("ihave2.csv");
    let ihave2_score = score_wallet_image(
        "ihave2.png [in-sample calibration]",
        &ihave2,
        &ihave2_expected,
        engine,
        &templates,
    );

    let ihave3 = load_fixture("ihave3.png");
    let ihave3_expected = wallet_manifest_cards("ihave3.expected.json", "ihave3.png");
    let (ihave3_exact, ihave3_total) = score_production_wallet(
        "ihave3.png [client capture]",
        &ihave3,
        &ihave3_expected,
        engine,
    );
    let ihave3_cards = scan_i_have_picker(&ihave3, &IconHashRegistry::new(), Some(engine));

    let raw_wallet_scans: Vec<serde_json::Value> = (4..=9)
        .map(|number| {
            let image_name = format!("ihave{number}.jpg");
            let image = load_fixture(&image_name);
            let cards = scan_i_have_picker(&image, &IconHashRegistry::new(), Some(engine));
            serde_json::json!({
                "image": image_name,
                "detectedCards": cards.len(),
                "cards": cards.iter().map(|card| serde_json::json!({
                    "name": card.display_name,
                    "count": card.detected_qty,
                    "confidence": card.confidence,
                })).collect::<Vec<_>>(),
            })
        })
        .collect();

    let wallet_images = vec![ihave_score, ihave1_score, ihave2_score];
    let exact_hits: u64 = wallet_images
        .iter()
        .map(|s| s["ctcCorrect"].as_u64().unwrap_or(0))
        .sum();
    let hybrid_exact_hits: u64 = wallet_images
        .iter()
        .map(|s| s["hybridCorrect"].as_u64().unwrap_or(0))
        .sum();
    let expected_cards: u64 = wallet_images
        .iter()
        .map(|s| s["expected"].as_u64().unwrap_or(0))
        .sum();
    let detected_cards: u64 = wallet_images
        .iter()
        .map(|s| s["detected"].as_u64().unwrap_or(0))
        .sum();
    let true_extra_cards: u64 = wallet_images
        .iter()
        .map(|s| s["extra"].as_u64().unwrap_or(0))
        .sum();

    // --- CE2.png: slot structure + Slot 0 quantity totals (160 Exalt / 297 Splinters) ---
    let ce2 = load_fixture("CE2.png");
    let reg = build_registry_from_ce2(&ce2);
    let ce2_frame = parse_exchange_frame(&ce2, &reg, Some(engine));
    let ce2_pass = ce2_frame.active_slot_count == 10
        && ce2_frame
            .slots
            .first()
            .is_some_and(|s| s.want_total == Some(160) && s.have_total == Some(297));
    if !ce2_pass {
        eprintln!(
            "CE2 mismatch: active {} slot0 {}x{}",
            ce2_frame.active_slot_count,
            ce2_frame
                .slots
                .first()
                .and_then(|s| s.want_total)
                .unwrap_or(0),
            ce2_frame
                .slots
                .first()
                .and_then(|s| s.have_total)
                .unwrap_or(0)
        );
    }

    // --- ratio.png: Alt tooltip trade rows ---
    let ratio = load_fixture("ratio.png");
    let tooltip = image::imageops::crop_imm(&ratio, 480, 158, 835 - 480, 818 - 158).to_image();
    let ratio_pass = match engine.scan_rgb(&tooltip, 1.0) {
        Ok(boxes) => {
            let book = parse_order_book(&boxes);
            let first_available = book.available.first();
            let first_competing = book.competing.first();
            let avail_ok = first_available.is_some_and(|t| {
                (t.left - 1.0).abs() < 1e-6
                    && (t.right - 108.80).abs() < 1e-6
                    && t.stock == 20
                    && !t.is_tail
            });
            let comp_ok = first_competing.is_some_and(|t| {
                (t.left - 1.0).abs() < 1e-6
                    && (t.right - 108.50).abs() < 1e-6
                    && t.stock == 434
                    && !t.is_tail
            });
            if !avail_ok || !comp_ok {
                eprintln!(
                    "ratio mismatch: available {}x{} (stock {:?} bbox {:?}) competing {}x{} (stock {:?} bbox {:?})",
                    first_available.map(|t| t.left).unwrap_or(0.0),
                    first_available.map(|t| t.right).unwrap_or(0.0),
                    first_available.map(|t| t.stock),
                    first_available.and_then(|t| t.bbox),
                    first_competing.map(|t| t.left).unwrap_or(0.0),
                    first_competing.map(|t| t.right).unwrap_or(0.0),
                    first_competing.map(|t| t.stock),
                    first_competing.and_then(|t| t.bbox),
                );
                let mut raw: Vec<&DetectedBox> = boxes.iter().collect();
                raw.sort_by_key(|b| (b.bbox[1], b.bbox[0]));
                for b in raw {
                    eprintln!(
                        "ratio raw OCR box {:?} {:?} conf {:.2}",
                        b.bbox, b.text, b.confidence
                    );
                }
            }
            avail_ok && comp_ok
        }
        Err(e) => {
            eprintln!("ratio scan failed: {e}");
            false
        }
    };

    // --- timing: one warm run each, then median of three ---
    let ihave_ms = {
        let mut run = || {
            let _ = scan_i_have_picker_cards(&ihave, engine);
        };
        median_ms(&mut run)
    };
    let ihave1_ms = {
        let mut run = || {
            let _ = scan_i_have_picker_cards(&ihave1, engine);
        };
        median_ms(&mut run)
    };
    let ihave2_ms = {
        let mut run = || {
            let _ = scan_i_have_picker_cards(&ihave2, engine);
        };
        median_ms(&mut run)
    };
    let ce2_ms = {
        let mut run = || {
            let _ = parse_exchange_frame(&ce2, &reg, Some(engine));
        };
        median_ms(&mut run)
    };
    let ratio_ms = {
        let mut run = || {
            if let Ok(boxes) = engine.scan_rgb(&tooltip, 1.0) {
                let _ = parse_order_book(&boxes);
            }
        };
        median_ms(&mut run)
    };

    let report = serde_json::json!({
        "bundle": bundle_label,
        "ce2Pass": ce2_pass,
        "ratioPass": ratio_pass,
        "exactHits": exact_hits,
        "hybridExactHits": hybrid_exact_hits,
        "expectedCards": expected_cards,
        "detectedCards": detected_cards,
        "trueExtraCards": true_extra_cards,
        "templateAvailable": template_available,
        "templateCoverageMissing": missing_digits,
        "templateSources": ["ihave2.png", "ihave.jpg"],
        "walletImages": wallet_images,
        "clientCapture": {
            "image": "ihave3.png",
            "exactHits": ihave3_exact,
            "expectedCards": ihave3_total,
            "cards": ihave3_cards.iter().map(|card| serde_json::json!({
                "name": card.display_name,
                "count": card.detected_qty,
                "confidence": card.confidence,
            })).collect::<Vec<_>>(),
        },
        "rawWalletScans": raw_wallet_scans,
        "medianMs": {
            "ihave.jpg": ihave_ms,
            "ihave1.png": ihave1_ms,
            "ihave2.png": ihave2_ms,
            "CE2.png": ce2_ms,
            "ratio.png": ratio_ms,
        },
        "peakWorkingSetBytes": peak_working_set_bytes(),
        "bundleBytes": bundle_bytes,
    });
    println!("HW_OCR_RESULT {report}");
    report
}

/// Model-backed comparison of one PP-OCRv6 bundle. `HW_OCR_BUNDLE` must point at a directory with
/// `det.onnx`, `rec.onnx` and `dict.txt`; a missing or unusable bundle is a failure, never a skip.
#[test]
#[ignore]
fn benchmark_wallet_ocr_v6() {
    let bundle = std::env::var("HW_OCR_BUNDLE").unwrap_or_default();
    assert!(
        !bundle.trim().is_empty(),
        "HW_OCR_BUNDLE must be set to the PP-OCRv6 bundle directory (det.onnx/rec.onnx/dict.txt)"
    );
    let bundle_path = PathBuf::from(bundle.trim());
    let bundle_dir = if bundle_path.is_absolute() {
        bundle_path
    } else {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join(bundle_path)
    };
    let mut engine = OcrEngine::load_v6(&bundle_dir)
        .unwrap_or_else(|e| panic!("Failed loading bundle {}: {e}", bundle_dir.display()));

    let bundle_bytes: u64 = ["det.onnx", "rec.onnx", "dict.txt"]
        .iter()
        .map(|name| {
            std::fs::metadata(bundle_dir.join(name))
                .unwrap_or_else(|e| panic!("bundle file {name}: {e}"))
                .len()
        })
        .sum();

    let _ = run_ocr_benchmark(&mut engine, &bundle_dir.display().to_string(), bundle_bytes);
}
