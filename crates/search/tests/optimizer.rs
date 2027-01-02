use oakentower_catalog::TypedItemCatalog;
use oakentower_combat::{SimConfig, observation_to_fight_record, simulate_seeds};
use oakentower_model::{ItemStats, Rotation, SlotKind};
use oakentower_records::{BoardSnapshot, FightObservation, ItemSnapshot, NumericTag};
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
    assert_eq!(search.layouts(), 26);
    let mut screened: Vec<_> = (0..26)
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
    let missing = SearchError::UnknownLayout(26);
    assert_eq!(search.screen(26), Err(missing));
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

/// A tower with one Bone Club.
fn rival(hp: f64, cooldown: f64, damage: f64) -> BoardSnapshot {
    BoardSnapshot {
        hp,
        max_hp: hp,
        items: vec![ItemSnapshot {
            instance_id: 100,
            slug: "bone_club".to_owned(),
            tier: 1,
            cooldown,
            base_cooldown: cooldown,
            damage,
            ..ItemSnapshot::default()
        }],
        ..BoardSnapshot::default()
    }
}

fn against(rival: BoardSnapshot) -> SearchConfig {
    SearchConfig {
        rival: Some(rival),
        seeds: 8,
        ..SearchConfig::default()
    }
}

#[test]
fn the_order_with_the_most_damage_is_not_the_one_with_the_most_wins() {
    // One Multicast slot: more damage with the attacker in it, more wins with the defender.
    let mut defender = item(2, "bone_club", 1, 3.0, 0.0);
    defender.stats.shield = 40.0;
    let mut board = board(vec![item(1, "bone_club", 0, 3.0, 20.0), defender]);
    board.slots[5] = SlotKind::Multicast;
    board.max_hp = Some(100.0);

    let damage = optimize(&board, &catalog(), &quick()).unwrap().best;
    assert_eq!(damage.items[0].slot, 5);
    assert_eq!(damage.score.rival, None);

    let config = against(rival(300.0, 3.0, 80.0));
    let wins = optimize(&board, &catalog(), &config).unwrap().best;
    assert_eq!(wins.items[1].slot, 5);
    assert_eq!(wins.score.rival.unwrap().win_rate, 1.0);

    // The other order loses the same fights.
    for (item, placement) in board.items.iter_mut().zip(&damage.items) {
        item.slot = placement.slot;
    }
    let loser = evaluate(&board, &catalog(), &config).unwrap().score;
    assert_eq!(loser.rival.unwrap().win_rate, 0.0);
}

#[test]
fn the_hp_lead_breaks_ties_between_win_rates() {
    // Every order wins. More Multicast wins sooner and with more HP.
    let mut board = board(vec![item(1, "bone_club", 0, 3.0, 20.0)]);
    board.slots[4] = SlotKind::Multicast;
    board.max_hp = Some(1000.0);
    let report = optimize(&board, &catalog(), &against(rival(200.0, 2.0, 5.0))).unwrap();
    let [current, best] = [&report.current, &report.best].map(|e| e.score.rival.unwrap());
    assert_eq!((current.win_rate, best.win_rate), (1.0, 1.0));
    assert!(best.hp_lead > current.hp_lead);
    assert_eq!(report.best.items[0].slot, 4);
    // The lead never outweighs a win.
    assert!(report.best.score.total - report.current.score.total < 0.5 / 8.0);
}

/// Every recorded fight gives the search the same results as `simulate_seeds`.
#[test]
fn a_rival_is_fought_like_in_a_batch_of_seeds() {
    let catalog = TypedItemCatalog::load_default().unwrap();
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../data/fixtures/combat");
    let mut fights = 0;
    for file in std::fs::read_dir(dir).unwrap() {
        let path = file.unwrap().path();
        let observation = FightObservation::from_path(&path).unwrap();
        let record = observation_to_fight_record(&observation, Some(&catalog)).unwrap();
        let mut initial = record.initial;
        initial.frame_times.clear();
        let board = Board::from_initial(&initial, &catalog);
        let config = SearchConfig {
            rival: Some(initial.opponent.clone()),
            speed: initial.speedup,
            fps: initial.room_speed,
            seeds: 2,
            ..SearchConfig::default()
        };
        let score = evaluate(&board, &catalog, &config).unwrap().score;
        let batch = simulate_seeds(&initial, Some(&catalog), SimConfig::default(), 0, 2).unwrap();
        let rival = score.rival.unwrap();
        assert_eq!(rival.win_rate, batch.player_win_rate.mean, "{path:?}");
        let lead = batch.player_hp.mean - batch.opponent_hp.mean;
        assert_eq!(rival.hp_lead, lead, "{path:?}");
        fights += 1;
    }
    assert!(fights > 0);
}

#[test]
fn a_higher_price_raises_the_score_of_midas_goblet() {
    let catalog = TypedItemCatalog::load_default().unwrap();
    let mut board = board(vec![
        PlacedItem::from_catalog(1, "midas_goblet", 0, 0, &catalog).unwrap(),
    ]);
    let unknown = optimize(&board, &catalog, &quick()).unwrap();
    assert_eq!(unknown.warnings.len(), 1);
    let mut score = |price: f64| {
        board.items[0].further_stats = vec![NumericTag {
            key: "price".to_owned(),
            value: price,
        }];
        let report = optimize(&board, &catalog, &quick()).unwrap();
        assert!(report.warnings.is_empty());
        report.best.score.total
    };
    assert!(score(60.0) > score(20.0));
}

#[test]
fn speed_changes_the_fight_but_not_the_unit_of_the_score() {
    let board = board(vec![item(1, "bone_club", 0, 4.1, 10.0)]);
    let dps = |speed| {
        let config = SearchConfig { speed, ..quick() };
        evaluate(&board, &catalog(), &config).map(|e| e.score.burst_dps)
    };
    assert_eq!((dps(1), dps(2)), (Ok(2.0), Ok(2.0)));
    let wrong = SearchError::InvalidConfig("speed");
    assert_eq!((dps(0), dps(3)), (Err(wrong.clone()), Err(wrong)));
}

#[test]
fn the_final_pass_can_be_split_and_stopped() {
    let mut board = board(vec![
        item(1, "time_pendant", 4, 2.0, 0.0),
        item(2, "bone_club", 0, 6.0, 100.0),
    ]);
    board.max_hp = Some(500.0);
    let catalog = catalog();
    for config in [quick(), against(rival(900.0, 2.0, 20.0))] {
        let search = Search::new(&board, &catalog, &config).unwrap();
        let screened: Vec<_> = (0..search.layouts())
            .map(|layout| Candidate {
                layout,
                score: search.screen(layout).unwrap(),
            })
            .collect();
        let finalists = search.finalists(&screened);
        assert!(!finalists.contains(&0) && finalists.len() <= config.finalists);
        let current = search.evaluate(0).unwrap();
        let all = finalists.iter().map(|&n| search.evaluate(n).unwrap());
        let report = search.report(current.clone(), all);
        assert_eq!(report, search.finish(&screened).unwrap());
        assert_eq!(report, optimize(&board, &catalog, &config).unwrap());

        let stopped = search.report(current.clone(), []);
        assert_eq!(stopped.best, current);
        let missing = SearchError::UnknownLayout(search.layouts());
        assert_eq!(search.evaluate(search.layouts()), Err(missing));
    }
}

#[test]
fn rival_early_stopping_matches_full_evaluation() {
    let mut attacker = item(1, "bone_club", 0, 3.0, 20.0);
    attacker.stats.crit = 40.0;
    let mut defender = item(2, "bone_club", 1, 3.0, 0.0);
    defender.stats.shield = 30.0;
    let mut board = board(vec![
        attacker,
        defender,
        item(3, "time_pendant", 4, 2.5, 0.0),
    ]);
    board.slots[3] = SlotKind::Multicast;
    board.max_hp = Some(220.0);
    let catalog = catalog();
    let config = SearchConfig {
        rival: Some(rival(240.0, 2.5, 45.0)),
        seeds: 16,
        ..SearchConfig::default()
    };
    let search = Search::new(&board, &catalog, &config).unwrap();
    let screened: Vec<_> = (0..search.layouts())
        .map(|layout| Candidate {
            layout,
            score: search.screen(layout).unwrap(),
        })
        .collect();
    let current = search.evaluate(0).unwrap();
    let full_others = search
        .finalists(&screened)
        .into_iter()
        .map(|layout| search.evaluate(layout).unwrap());
    let full_report = search.report(current, full_others);
    assert_eq!(search.finish(&screened).unwrap(), full_report);
    assert_eq!(optimize(&board, &catalog, &config).unwrap(), full_report);
}

#[test]
fn passive_crn_racing_matches_full_evaluation() {
    let mut club = item(1, "bone_club", 0, 3.0, 80.0);
    club.stats.crit = 35.0;
    let mut tome = item(2, "hunters_tome", 1, 4.0, 15.0);
    tome.stats.crit = 25.0;
    let mut board = board(vec![club, tome, item(3, "time_pendant", 4, 2.0, 0.0)]);
    board.slots[2] = SlotKind::Multicast;
    board.slots[5] = SlotKind::Crit;
    let catalog = catalog();
    let config = SearchConfig {
        seeds: 32,
        approximate_finish: true,
        ..SearchConfig::default()
    };
    let search = Search::new(&board, &catalog, &config).unwrap();
    let screened: Vec<_> = (0..search.layouts())
        .map(|layout| Candidate {
            layout,
            score: search.screen(layout).unwrap(),
        })
        .collect();
    let current = search.evaluate(0).unwrap();
    let full_others = search
        .finalists(&screened)
        .into_iter()
        .map(|layout| search.evaluate(layout).unwrap());
    let full_report = search.report(current, full_others);
    let raced_report = search.finish(&screened).unwrap();
    assert_eq!(raced_report.best, full_report.best);
    assert_eq!(raced_report, full_report);
}

#[test]
fn default_finish_matches_full_evaluation_on_rare_crit_counterexample() {
    let catalog = TypedItemCatalog::load_default().unwrap();
    let mut club = item(1, "bone_club", 0, 18.0, 25.0);
    club.stats.crit = 1.0;
    let mut board = board(vec![club]);
    board.slots[0] = SlotKind::Damage;
    board.slot_stats[0] = Some(1.0);
    board.slots[1] = SlotKind::Crit;
    board.slot_stats[1] = Some(8.0);
    let config = SearchConfig {
        seeds: 32,
        ..SearchConfig::default()
    };
    let search = Search::new(&board, &catalog, &config).unwrap();
    let screened: Vec<_> = (0..search.layouts())
        .map(|layout| Candidate {
            layout,
            score: search.screen(layout).unwrap(),
        })
        .collect();
    let current = search.evaluate(0).unwrap();
    let full_others = search
        .finalists(&screened)
        .into_iter()
        .map(|layout| search.evaluate(layout).unwrap());
    let full_report = search.report(current, full_others);
    let finish_report = search.finish(&screened).unwrap();
    assert_eq!(finish_report, full_report);
    assert_eq!(finish_report.best.items[0].slot, 1);
    assert!(finish_report.best.score.total > finish_report.current.score.total);
}

#[test]
fn successive_halving_on_large_noisy_board_finds_optimal_layout() {
    let mut strong = item(1, "bone_club", 0, 3.0, 120.0);
    strong.stats.crit = 35.0;
    let mut medium = item(2, "bone_club", 1, 3.0, 30.0);
    medium.stats.crit = 25.0;
    let mut board = board(vec![
        strong,
        medium,
        item(3, "bone_club", 2, 3.0, 5.0),
        item(4, "time_pendant", 3, 2.0, 0.0),
        item(5, "twilights_edge", 4, 3.0, 10.0),
        item(6, "hunters_tome", 5, 4.0, 10.0),
    ]);
    board.slots = [
        SlotKind::Damage,
        SlotKind::Crit,
        SlotKind::Multicast,
        SlotKind::Shock,
        SlotKind::Poison,
        SlotKind::Night,
    ];
    let catalog = catalog();
    let config = SearchConfig {
        finalists: 8,
        seeds: 16,
        ..SearchConfig::default()
    };
    let search = Search::new(&board, &catalog, &config).unwrap();
    assert!(search.layouts() > 256);

    let report = optimize(&board, &catalog, &config).unwrap();
    assert!(report.best.score.total > report.current.score.total);
    // The strongest club belongs in the Multicast slot with Time Pendant directly above it.
    assert_eq!(report.best.items[0].slot, 2);
    assert_eq!(report.best.items[3].slot, 0);

    // Full evaluation of the returned best layout matches its reported score exactly.
    let mut best_board = board.clone();
    for (placed, best_pos) in best_board.items.iter_mut().zip(&report.best.items) {
        placed.slot = best_pos.slot;
        placed.rotation = best_pos.rotation;
    }
    let verified = evaluate(&best_board, &catalog, &config).unwrap();
    assert_eq!(verified.score, report.best.score);
}

#[test]
fn toxic_day_7_finds_stronger_implicit_poison_slot() {
    let catalog = catalog();
    let mut board = board(vec![item(1, "bone_club", 0, 3.0, 10.0)]);
    board.day = 7;
    board.perks = vec!["perk3".to_owned()];
    board.slots[0] = SlotKind::Poison;
    board.slot_stats[0] = Some(3.0);
    board.slots[1] = SlotKind::Poison;
    board.slot_stats[1] = None;
    let config = SearchConfig {
        seeds: 2,
        ..SearchConfig::default()
    };
    let report = optimize(&board, &catalog, &config).unwrap();
    assert_eq!(report.best.items[0].slot, 1);
    assert!(report.best.score.total > report.current.score.total);
}

#[test]
fn sword_techniques_buffs_item_with_granted_sword_class() {
    let catalog = TypedItemCatalog::load_default().unwrap();
    let mut club = PlacedItem::from_catalog(2, "bone_club", 3, 1, &catalog).unwrap();
    club.granted_types.push("Sword".to_owned());
    let mut techniques = PlacedItem::from_catalog(1, "sword_techniques", 2, 0, &catalog).unwrap();
    techniques.rotation = Some(Rotation::Down);
    let mut board = board(vec![techniques, club]);
    board.perks = vec!["turner".to_owned()];
    let config = SearchConfig {
        rotation_perks: vec!["turner".to_owned()],
        seeds: 4,
        ..SearchConfig::default()
    };
    let report = optimize(&board, &catalog, &config).unwrap();
    assert!(report.best.score.total > report.current.score.total);
}

#[test]
fn rainbow_rod_is_not_pruned_as_invalid_target_for_amber() {
    let catalog = TypedItemCatalog::load_default().unwrap();
    let rod = PlacedItem::from_catalog(1, "rainbow_rod", 0, 0, &catalog).unwrap();
    let mut amber = PlacedItem::from_catalog(2, "amber", 2, 1, &catalog).unwrap();
    amber.rotation = Some(Rotation::Right);
    let club = PlacedItem::from_catalog(3, "bone_club", 0, 2, &catalog).unwrap();
    let mut board = board(vec![rod, amber, club]);
    board.packs = vec!["crystal".to_owned()];
    board.perks = vec!["turner".to_owned()];
    let config = SearchConfig {
        rotation_perks: vec!["turner".to_owned()],
        seeds: 32,
        ..SearchConfig::default()
    };
    let layouts =
        oakentower_search::Layouts::new(&board, &catalog, &config.rotation_perks).unwrap();
    // Some enumerated layout must have Amber facing Rainbow Rod.
    let has_amber_facing_rod = (0..layouts.len()).any(|idx| {
        let layout = layouts.placements(idx).unwrap();
        let rod_slot = layout[0].slot;
        let amber_slot = layout[1].slot;
        let amber_rot = layout[1]
            .rotation
            .unwrap_or_else(|| oakentower_combat::effects::default_rotation("amber"));
        oakentower_model::adjacent_slot(u16::from(amber_slot), amber_rot)
            == Some(u16::from(rod_slot))
    });
    assert!(has_amber_facing_rod);
    let report = optimize(&board, &catalog, &config).unwrap();
    assert!(report.best.score.total > report.current.score.total);
}

#[test]
fn negative_weights_keep_corner_placements_for_pan() {
    let catalog = TypedItemCatalog::load_default().unwrap();
    let mut items = vec![
        PlacedItem::from_catalog(1, "bone_club", 0, 0, &catalog).unwrap(),
        PlacedItem::from_catalog(2, "bone_club", 0, 1, &catalog).unwrap(),
        PlacedItem::from_catalog(3, "pan", 0, 2, &catalog).unwrap(),
        PlacedItem::from_catalog(4, "bone_club", 0, 3, &catalog).unwrap(),
        PlacedItem::from_catalog(5, "bone_club", 0, 4, &catalog).unwrap(),
        PlacedItem::from_catalog(6, "bone_club", 0, 5, &catalog).unwrap(),
    ];
    for item in &mut items {
        item.stats.crit = 0.0;
    }
    let board = board(items);
    let config = SearchConfig {
        burst_weight: -1.0,
        sustained_weight: -1.0,
        carry_weight: 0.0,
        seeds: 1,
        ..SearchConfig::default()
    };
    let report = optimize(&board, &catalog, &config).unwrap();
    assert!(matches!(report.best.items[2].slot, 0 | 1 | 4 | 5));
    assert!(report.best.score.total > report.current.score.total);
}

#[test]
fn a_rival_needs_a_complete_and_valid_input() {
    let mut board = board(vec![item(1, "bone_club", 0, 3.0, 5.0)]);
    let check = |board: &Board, rival| evaluate(board, &catalog(), &against(rival)).unwrap_err();
    let valid = rival(100.0, 3.0, 5.0);
    let missing = SearchError::InvalidBoard("max_hp");
    assert_eq!(check(&board, valid.clone()), missing);
    board.max_hp = Some(100.0);
    let mut wrong = valid.clone();
    wrong.items[0].instance_id = 1;
    assert_eq!(check(&board, wrong), SearchError::DuplicateId(1));
    let wrong = check(&board, rival(f64::NAN, 3.0, 5.0));
    assert!(matches!(wrong, SearchError::InvalidRival(_)));

    let mut incomplete = valid;
    incomplete.items[0].slug = "wild_magic".to_owned();
    let report = optimize(&board, &catalog(), &against(incomplete)).unwrap();
    let found: Vec<_> = report.warnings.iter().map(ToString::to_string).collect();
    assert_eq!(
        found,
        ["rival: wild_magic (star 0): ability is not simulated"]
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

        board.max_hp = Some(2000.0);
        let config = SearchConfig {
            rival: Some(rival(2000.0, 3.0, 60.0)),
            ..config
        };
        let start = std::time::Instant::now();
        let report = optimize(&board, &catalog(), &config).unwrap();
        println!(
            "{label} against a rival: {:?}, {:?}",
            start.elapsed(),
            report.best.score
        );
    }
}
