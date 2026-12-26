use oakentower_catalog::TypedItemCatalog;
use oakentower_model::{ItemStats, Rotation, SlotKind};
use oakentower_search::{
    Board, Candidate, PlacedItem, Search, SearchConfig, SearchError, Warning, evaluate, optimize,
};

fn record(slug: &str, tag: &str, ability: Option<&str>) -> String {
    let ability = ability.map_or("null".to_owned(), |text| format!(r#"{{"0":"{text}"}}"#));
    let star = if slug == "nightquill" {
        r#"{"cost":1}"#
    } else {
        r#"{"cooldown":4,"damage":10}"#
    };
    format!(
        r#"{{"id":"{slug}","damage_type":"Melee","tags":["{tag}"],"packs":["Neutral"],
        "star_stats":{{"0":{star},"1":{star},"2":{star},"3":{star}}},"abilities":{ability}}}"#
    )
}

fn catalog() -> TypedItemCatalog {
    let records = [
        record("bone_club", "Mace", None),
        record("time_pendant", "Amulet", Some("Cooldown.")),
        record("twilights_edge", "Sword", Some("Start of Combat.")),
        record("nightquill", "Amulet", Some("Start of Combat.")),
        record("hunters_tome", "Spell", Some("Permanent damage.")),
        record("wild_magic", "Artifact", Some("Replaces an item.")),
        record("piggy_bank", "Artifact", Some("Sell value.")),
    ];
    TypedItemCatalog::from_records(records.iter().map(String::as_str)).unwrap()
}

fn item(id: u64, slug: &str, slot: u8, cooldown: f64, damage: f64) -> PlacedItem {
    PlacedItem {
        id,
        slug: slug.to_owned(),
        slot,
        stats: ItemStats {
            cooldown,
            damage,
            ..ItemStats::default()
        },
        ..PlacedItem::default()
    }
}

fn board(items: Vec<PlacedItem>) -> Board {
    Board {
        day: 1,
        items,
        ..Board::default()
    }
}

fn quick() -> SearchConfig {
    SearchConfig {
        seeds: 2,
        ..SearchConfig::default()
    }
}

#[test]
fn time_pendant_ends_up_above_the_strongest_item() {
    let board = board(vec![
        item(1, "time_pendant", 4, 2.0, 0.0),
        item(2, "bone_club", 0, 6.0, 100.0),
        item(3, "bone_club", 1, 6.0, 5.0),
    ]);
    let report = optimize(&board, &catalog(), &quick()).unwrap();
    assert_eq!(report.best.items[1].slot, report.best.items[0].slot + 2);
    assert!(report.best.score.total > report.current.score.total);
    assert_eq!(report.current.items[0].slot, 4);
    assert!(report.warnings.is_empty());
}

#[test]
fn rotation_is_searched_only_with_the_configured_perk() {
    // The buffed slots share a row, so the pendant helps there only when it is turned.
    let mut board = board(vec![
        item(1, "time_pendant", 4, 2.0, 0.0),
        item(2, "bone_club", 5, 6.0, 100.0),
    ]);
    board.slots[4] = SlotKind::Multicast;
    board.slots[5] = SlotKind::Multicast;
    board.perks = vec!["turner".to_owned()];

    let fixed = optimize(&board, &catalog(), &quick()).unwrap();
    assert_eq!(fixed.best.items[0].rotation, None);
    let unknown = Warning::UnknownPerk {
        perk: "turner".to_owned(),
    };
    assert_eq!(fixed.warnings, [unknown]);

    let config = SearchConfig {
        rotation_perks: vec!["Turner".to_owned()],
        ..quick()
    };
    let rotated = optimize(&board, &catalog(), &config).unwrap();
    assert!(rotated.warnings.is_empty());
    assert!(rotated.best.score.total > fixed.best.score.total);
    let facing = rotated.best.items[0].rotation;
    assert!(matches!(facing, Some(Rotation::Left | Rotation::Right)));
}

#[test]
fn layouts_can_be_screened_in_any_order() {
    let mut board = board(vec![
        item(1, "time_pendant", 4, 2.0, 0.0),
        item(2, "bone_club", 0, 6.0, 100.0),
        item(3, "twilights_edge", 1, 6.0, 5.0),
    ]);
    board.slots[2] = SlotKind::Night;
    let (catalog, config) = (catalog(), quick());
    let search = Search::new(&board, &catalog, &config).unwrap();
    assert_eq!(search.layouts(), 120);
    let mut screened: Vec<_> = (0..120)
        .rev()
        .map(|layout| Candidate {
            layout,
            score: search.screen(layout).unwrap(),
        })
        .collect();
    let report = optimize(&board, &catalog, &config).unwrap();
    assert_eq!(search.finish(&screened).unwrap(), report);

    // Repeated candidates do not push others out.
    screened.extend(screened.clone());
    assert_eq!(search.finish(&screened).unwrap(), report);
    let missing = SearchError::UnknownLayout(120);
    assert_eq!(search.screen(120), Err(missing));
}

#[test]
fn slot_bonuses_and_shock_damage_of_the_tower_count() {
    let mut board = board(vec![item(1, "bone_club", 0, 4.0, 10.0)]);
    let dps = |board: &Board| {
        evaluate(board, &catalog(), &quick())
            .unwrap()
            .score
            .burst_dps
    };
    board.slots[0] = SlotKind::Damage;
    assert_eq!(dps(&board), 3.6);
    board.slot_stats[0] = Some(5.0);
    assert_eq!(dps(&board), 3.0);

    board.slots[0] = SlotKind::Shock;
    board.slot_stats[0] = None;
    let usual = dps(&board);
    board.shock_damage = Some(100.0);
    assert!(dps(&board) > usual);
    board.shock_damage = Some(-1.0);
    assert!(evaluate(&board, &catalog(), &quick()).is_err());
}

#[test]
fn start_of_combat_item_takes_the_night_slot() {
    let mut board = board(vec![
        item(1, "twilights_edge", 0, 3.0, 5.0),
        item(2, "bone_club", 3, 3.0, 5.0),
    ]);
    board.slots[3] = SlotKind::Night;
    let report = optimize(&board, &catalog(), &quick()).unwrap();
    assert_eq!(report.best.items[0].slot, 3);
}

#[test]
fn carry_gain_only_counts_permanent_growth() {
    let score = |slug: &str, cooldown: f64| {
        let board = board(vec![item(1, slug, 0, cooldown, 5.0)]);
        evaluate(&board, &catalog(), &quick()).unwrap().score
    };
    let growing = score("hunters_tome", 3.0);
    // Ten casts in 30 seconds add 10 permanent damage to each of the next ten casts.
    assert!((growing.carry_gain - 10.0 * 10.0 / 30.0).abs() < 1e-9);
    let expected =
        0.5 * growing.burst_dps + 0.5 * growing.sustained_dps + 0.25 * growing.carry_gain;
    assert!((growing.total - expected).abs() < 1e-9);

    assert_eq!(score("bone_club", 3.0).carry_gain, 0.0);
    // An item without a cooldown stays passive in the next fight.
    assert_eq!(
        score("nightquill", 0.0),
        oakentower_search::Score::default()
    );
}

#[test]
fn burst_and_sustained_windows_split_at_ten_seconds() {
    // Casts at 4, 8, 12, ... seconds: two of seven land in the first window.
    let board = board(vec![item(1, "bone_club", 0, 4.0, 10.0)]);
    let score = evaluate(&board, &catalog(), &quick()).unwrap().score;
    assert_eq!((score.burst_dps, score.sustained_dps), (2.0, 2.5));
}

#[test]
fn equal_layouts_keep_the_current_one_and_results_repeat() {
    let mut board = board(vec![
        item(1, "bone_club", 5, 3.0, 5.0),
        item(2, "bone_club", 2, 3.0, 5.0),
    ]);
    let first = optimize(&board, &catalog(), &quick()).unwrap();
    assert_eq!(first.best, first.current);
    assert_eq!(first, optimize(&board, &catalog(), &quick()).unwrap());

    board.items.clear();
    let report = optimize(&board, &catalog(), &quick()).unwrap();
    assert_eq!(report.best.score.total, 0.0);
}

#[test]
fn warnings_list_everything_the_score_leaves_out() {
    let mut board = board(vec![
        item(1, "wild_magic", 0, 3.0, 5.0),
        item(2, "wild_magic", 1, 3.0, 5.0),
        item(3, "piggy_bank", 2, 3.0, 5.0),
        item(4, "mystery", 3, 3.0, 5.0),
        item(5, "bone_club", 4, 3.0, 5.0),
    ]);
    board.slots[1] = SlotKind::Frog;
    board.slots[2] = SlotKind::Time;
    board.perks = ["perk1", "perk12", "perk99"].map(str::to_owned).to_vec();
    let config = SearchConfig {
        seeds: 1,
        finalists: 1,
        ..SearchConfig::default()
    };
    let found: Vec<String> = optimize(&board, &catalog(), &config)
        .unwrap()
        .warnings
        .iter()
        .map(ToString::to_string)
        .collect();
    assert_eq!(
        found,
        [
            "wild_magic (star 0): ability is not simulated",
            "piggy_bank (star 0): ability works outside combat and is not scored",
            "mystery: not in the catalog, only its stats are simulated",
            "slot 1 (frog): effect is not simulated",
            "slot 2 (time): works between fights and is not scored",
            "perk99: unknown perk, ignored",
        ]
    );
}

#[test]
fn invalid_boards_are_rejected() {
    let check = |items| optimize(&board(items), &catalog(), &quick()).unwrap_err();
    let club = |id, slot| item(id, "bone_club", slot, 3.0, 5.0);
    assert_eq!(
        check(vec![club(1, 0), club(2, 0)]),
        SearchError::SlotOccupied { slot: 0 }
    );
    assert_eq!(
        check(vec![club(1, 0), club(1, 1)]),
        SearchError::DuplicateId(1)
    );
    assert_eq!(
        check(vec![club(1, 6)]),
        SearchError::SlotOutOfRange { id: 1, slot: 6 }
    );
    assert_eq!(
        check(vec![item(1, "bone_club", 0, 3.0, f64::NAN)]),
        SearchError::InvalidStat {
            id: 1,
            stat: "damage"
        }
    );
    let mut free = club(1, 0);
    free.stats.cost = -1.0;
    assert_eq!(
        check(vec![free]),
        SearchError::InvalidStat {
            id: 1,
            stat: "cost"
        }
    );
    let config = SearchConfig {
        seeds: 0,
        ..quick()
    };
    assert_eq!(
        optimize(&board(vec![]), &catalog(), &config).unwrap_err(),
        SearchError::InvalidConfig("seeds")
    );
}

/// Run with `cargo test --release -p oakentower-search -- --ignored --nocapture`.
#[test]
#[ignore = "timing on a full six-item board"]
fn full_board_timing() {
    let items = ["time_pendant", "twilights_edge", "hunters_tome"];
    let mut board = board(
        (0u8..6)
            .map(|slot| {
                let slug = items.get(usize::from(slot)).unwrap_or(&"bone_club");
                let damage = 5.0 + f64::from(slot);
                item(u64::from(slot), slug, slot, 3.0, damage)
            })
            .collect(),
    );
    board.slots[3] = SlotKind::Night;
    for (label, rotation_perks) in [("fixed", vec![]), ("rotating", vec!["turner".to_owned()])] {
        board.perks.clone_from(&rotation_perks);
        let config = SearchConfig {
            rotation_perks,
            ..SearchConfig::default()
        };
        let start = std::time::Instant::now();
        let report = optimize(&board, &catalog(), &config).unwrap();
        println!("{label}: {:?}, {:?}", start.elapsed(), report.best.score);
    }
}
