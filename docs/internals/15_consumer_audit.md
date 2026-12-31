# Consumer audit

Who calls the public entry points, and what may happen to them. Checked at revision `0cb2e8d` for
[#97](https://github.com/KyleDerZweite/oakentower-rs/issues/97). The audit changes no API.

**Result:** 91 entries, all `keep`: 44 API methods, 8 WASM exports, 11 CLI commands, 17 groups of Rust items
and 11 stored formats. None is `deprecate` or `retire`.
[Not ready to deprecate](#not-ready-to-deprecate) lists what is missing for the closest candidates.

## Rules

| Decision | Condition |
| --- | --- |
| `keep` | A consumer calls it, its replacement is not tested there, or there is no replacement |
| `deprecate` | Every known consumer passed its tests on the replacement, and a release announces the end |
| `retire` | It was deprecated in a release, no known consumer is left, and the removal is approved |

OTFR, combat and the independent mechanics (shop, loot, health, progression, encounters, placement and
build codes) stay available whatever happens to the run API.

## Consumers

| Consumer | Revision | Uses | Tested against |
| --- | --- | --- | --- |
| This repository | `0cb2e8d` | Everything below | The tests named in each table, run by [CI](../../.github/workflows/ci.yml) |
| [oakhall](https://github.com/KyleDerZweite/oakhall), the web app | `b003c80` | WASM, `bundle`, `rules`, `data/` | `5ef2175`, its pin. CI passed |
| A downstream Rust consumer | Not public | Library crates by path, `replay`, `check-run` | `0cb2e8d`. Its workspace tests passed |

Other users are unknown. The repository has no release and no tag, so no download count can show them.

**Rollback:** there is no release to return to, so a rollback point is a commit.

| Entry points | Rollback point |
| --- | --- |
| All that the web app uses, and both envelopes with the legacy header | `5ef2175` |
| `decodeOtrr`, `decodeOtfr`, `validateOtrr`, `validateOtfr` | `05ae96b`, the last revision without them |
| `progression.*`, `Progress`, the `economy` helpers of #103, `FightEnd` | `38cb63d`, the last revision without them |
| Library crates for the downstream Rust consumer | `562e1fd`, the revision it passed on before `0cb2e8d` |

## How the lists were made

| List | Command or source |
| --- | --- |
| Rust items | `grep -nE '^pub (use\|mod\|fn\|struct\|trait)' crates/*/src/lib.rs` |
| Crates used inside the workspace | `git grep -l 'oakentower_<crate>' -- crates apps` |
| JSON API methods | `oaken-rs api --list`, 44 names. A test in [`cmd_api.rs`](../../apps/cli/src/cmd_api.rs) compares them with the WASM dispatch |
| CLI commands | `oaken-rs --help` |
| WASM exports | `grep -A1 wasm_bindgen crates/wasm/src/lib.rs` |
| Saved states | `git grep -nE 'const (MODULE\|SCHEMA)' -- crates/api/src` |
| Stored records | `git grep -n 'FORMAT_VERSION: FormatVersion' -- crates/records/src` |
| Calls of the web app | In oakhall: `git grep -nE "'(shop\|loot\|health\|progression\|encounters\|run\|fight\|placement\|build_code)\.[a-z_]+'"` |

## JSON API

The same names work in Rust, in `oaken-rs api` and, except for `*.rules` and `static_rules`, in
`Simulator.call`. "Golden" is [`golden.rs`](../../crates/api/tests/golden.rs). The WASM tests repeat every
golden exchange.

| Entry points | Web app | Tested by | Replacement | Decision |
| --- | --- | --- | --- | --- |
| `shop.start`, `shop.apply`, `shop.chances` | Shop page | Golden, oakhall `run.test.ts` | None | `keep` |
| `shop.search`, `shop.plan` | Shop page | `shop.rs`, oakhall `run.test.ts` | None | `keep` |
| `shop.prices` | No call | `shop.rs` | `prices` in the result of `shop.start` and `shop.apply`, but only for a shop that is open | `keep` |
| `loot.open`, `loot.chances`, `loot.batch` | Chest and present pages | Golden, oakhall `run.test.ts` | None | `keep` |
| `loot.open_next` | No call | Golden | `loot.open` with the next `index`, but on another random stream | `keep` |
| `health.table` | Health page, build | Golden, oakhall `run.test.ts` | None | `keep` |
| `progression.start`, `progression.apply` | No call yet, see [oakhall #72](https://github.com/KyleDerZweite/oakhall/issues/72) | Golden, `progression.rs` of the run crate | None | `keep` |
| `encounters.options`, `encounters.draw`, `encounters.choose`, `encounters.choose_blessing` | No call | `encounters.rs` | None | `keep` |
| `run.start`, `run.legal_actions`, `run.apply` | Only `leveling.test.ts` | Golden, `run.rs`, oakhall `leveling.test.ts` | `progression.*` for gold, XP, level and max HP. None for the whole run. Not tested in the web app | `keep` |
| `run.tower` | No call | `run.rs` | None | `keep` |
| `run.to_shop`, `run.from_shop`, `run.return_shop` | No call | `run.rs` | None. `shop.start` cannot take existing offers | `keep` |
| `fight.run`, `fight.batch` | Combat page | Golden, oakhall `fight.test.ts` | None | `keep` |
| `fight.support` | No call. The page uses `static_rules` | Golden | None | `keep` |
| `placement.score`, `placement.compare`, `placement.finish` | Combat page | Golden, oakhall `fight.test.ts` | None | `keep` |
| `placement.oak_score`, `placement.oak_compare`, `placement.oak_finish` | Combat page | Golden, `placement_oak.rs`, oakhall `fight.test.ts` | None | `keep` |
| `build_code.decode`, `build_code.encode` | Combat page | Golden, oakhall `fight.test.ts` | None | `keep` |
| `shop.rules`, `loot.rules`, `health.rules`, `encounters.rules`, `run.rules`, `fight.rules`, `placement.rules`, `build_code.rules` | No call | `every_module_lists_its_rules` in `contract.rs` | `modules` in `static_rules` has the same lists | `keep` |
| `static_rules` | `rules.json`, read by the pages | `static_rules.rs`, oakhall `simulator.test.ts` | None | `keep` |

## WASM exports

| Export | Web app | Tested by | Decision |
| --- | --- | --- | --- |
| `new Simulator(bundle)`, `Simulator.call` | Worker, build, tests | `entries.rs`, oakhall `simulator.test.ts` | `keep` |
| `Simulator.staticRules`, `gameVersion` | Tests | `entries.rs`, oakhall `simulator.test.ts` | `keep` |
| `decodeOtrr`, `validateOtrr` | Not in its pin. Planned in [oakhall #71](https://github.com/KyleDerZweite/oakhall/issues/71) | No test of the exports. `run/tests.rs` covers the Rust functions behind them | `keep` |
| `decodeOtfr`, `validateOtfr` | Not in its pin. No plan known | No test of the exports. The tests in `records/src/lib.rs` cover the Rust functions | `keep` |

## CLI

| Command | Outside consumer | Tested by | Decision |
| --- | --- | --- | --- |
| `optimize`, `build-code`, `fight`, `api` | None known | `cli_v1.rs` | `keep` |
| `combat`, `shop`, `--list-quirks` | None known | `examples.rs` | `keep` |
| `replay` | Downstream Rust consumer, by hand | `examples.rs` | `keep` |
| `check-run` | Downstream Rust consumer, by hand | `examples.rs` | `keep` |
| `bundle`, `rules` | Build of the web app | No test here. The build and `simulator.test.ts` of oakhall use both files | `keep` |

## Rust crates

"Downstream" means that the downstream Rust consumer calls it outside of tests, unless noted.

| Items | Used here by | Downstream | Tested by | Replacement | Decision |
| --- | --- | --- | --- | --- | --- |
| `oakentower-model` | All library crates except `rng` | Yes | Tests of its dependents | None | `keep` |
| `oakentower-rng` | `combat`, `shop`, `rewards`, `environment`, `run`, API, CLI | Yes | Unit tests | None | `keep` |
| `oakentower-catalog` | `combat`, `search`, `shop`, `rewards`, `environment`, `run`, `build`, API, CLI | Yes | Unit tests | None | `keep` |
| `oakentower-records`: envelope, boards, provenance, checks | `combat`, `run`, `search`, `build`, API, WASM, CLI | Yes | Unit tests | None | `keep` |
| `oakentower-records`: fight records and observations (OTFR) | `combat`, WASM, CLI | Yes | Unit tests, `otfr_replay.rs`, `fixtures.rs` | None | `keep` |
| `oakentower-records`: run records (OTRR) | WASM, CLI | Yes. It has no decoder of its own | `run/tests.rs` | None | `keep` |
| `FightReference`, `verify_fight_links` | CLI | Yes | `fight_reference_identifies_its_fight`, `fight_links_are_compared_with_their_files` | None. See [Fight links](#fight-links-and-the-legacy-header) | `keep` |
| `oakentower-combat`: engine, replay, seeds, setup, effects | `search`, `run`, `build`, API, CLI | Yes | `crates/combat/tests` | None | `keep` |
| `oakentower-combat`: `simulate`, `simulate_with_hits` | CLI `combat` | No | Unit tests | None | `keep` |
| `oakentower-search` | API | Yes | `optimizer.rs` | None | `keep` |
| `oakentower-shop` | `run`, API, CLI | Yes | `recorded_shops.rs`, `item_texts.rs` | None | `keep` |
| `oakentower-environment`: `RunState`, `Action` and rules | `run`, API | Yes | `run.rs`, `atomic.rs` | None | `keep` |
| `oakentower-environment`: `economy`, `Progress` (leveling) | `run`, API | Yes | Unit tests, `progression.rs` of the run crate | None | `keep` |
| `oakentower-rewards` | `environment`, API | Only through `environment` | Unit tests, `loot.rs` of the API | None | `keep` |
| `oakentower-run` | API | Only as the reference in a test | `crates/run/tests` | None for the API | `keep` |
| `oakentower-build` | API | Yes | `codes.rs` | None | `keep` |
| `oakentower-api` | WASM, CLI | No | `crates/api/tests` | None | `keep` |

## Stored formats

| Format | Version | Stored by | Reader and test | Decision |
| --- | --- | --- | --- | --- |
| OTFR | `0.2.0` | Recorders | `decode`, `otfr_replay.rs` | `keep` |
| OTRR | `0.2.0` | Recorders | `decode`, `run/tests.rs` | `keep` |
| Detection of the legacy header | `1` | Files written before the `0.2.0` envelope | Current builds only name it as an error, tested in `run/tests.rs`. Builds up to `5ef2175` read it | `keep` |
| Saved shop state | `schema` 1 | Web app, in memory only | `a_shop_from_json_goes_on_like_an_uninterrupted_one` | `keep` |
| Saved loot state | `schema` 1 | No known consumer stores it. The web app reads its `offers` | `loot_from_json_goes_on_like_an_uninterrupted_one` | `keep` |
| Saved run state | `schema` 1 | Web app, only inside `leveling.test.ts` | `a_run_from_json_goes_on_like_an_uninterrupted_one` | `keep` |
| `progression` state | None | No known consumer | `json_round_trips_the_request` | `keep` |
| Fight observation JSON | `schema_version` 1 | [`data/fixtures`](../../data/fixtures/), web app build | `fixtures.rs` | `keep` |
| Catalog bundle | Game version | Web app build, CLI binary | `a_bundle_gives_the_same_catalog` | `keep` |
| Static rules JSON | `schema` 1 | Web app build | `the_text_never_changes_between_runs` | `keep` |
| Build codes | Defined by the game | Players, web app | `codes.rs` | `keep` |

The three saved states have had the same layout since `5ef2175`: their types and golden files did not change.

## Fight links and the legacy header

Both findings hold at `0cb2e8d`, checked with a synthetic fight:

| Case | Result of `verify_fight_links` | Cause |
| --- | --- | --- |
| The file has the legacy header | `Unavailable`, and `is_ok()` stays `true`. `check-run` therefore succeeds | `read_from_path` rejects the header |
| The same fight, converted to the current header, with the CRC32 of the legacy file in the run | `Mismatched` on `otfr_crc32`, although the content is equal | `check_fight` encodes the fight again. The CRC32 covers the header |

The second case will also affect files written before the next patch bump of the envelope, because `encode`
always writes the newest version. Until this is fixed, compare the last four bytes of the original
file with `otfr_crc32`.

## Open work per consumer

| Consumer | Work | Until then |
| --- | --- | --- |
| Web app | [#74](https://github.com/KyleDerZweite/oakhall/issues/74): new pin and Lucky Shop flow. `run.test.ts` expects `empty_pool`, which such a shop no longer returns | Pin stays `5ef2175` |
| Web app | [#72](https://github.com/KyleDerZweite/oakhall/issues/72): replace the run loop in `leveling.test.ts` with `progression.*` | `run.start`, `run.legal_actions` and `run.apply` stay |
| Web app | [#71](https://github.com/KyleDerZweite/oakhall/issues/71), then [#73](https://github.com/KyleDerZweite/oakhall/issues/73): offline decoding with `decodeOtrr` and `validateOtrr` | Uploads stay off ([#70](https://github.com/KyleDerZweite/oakhall/issues/70)) |
| Downstream Rust consumer | Replace or drop its test against `oakentower-run` before that crate can go | The crate stays |
| This repository | Fix the fight links. Test the four record exports, `bundle` and `rules` | All stay |

## Not ready to deprecate

| Candidate | Missing evidence | Missing approval |
| --- | --- | --- |
| `run.start`, `run.legal_actions`, `run.apply`, saved run state | oakhall #72 tested on a new pin. A replacement for callers that play whole runs | Release decision |
| `run.tower`, `run.to_shop`, `run.from_shop`, `run.return_shop` | Proof that nobody outside the known consumers calls them. They only make sense with the run API, so decide them together | Release decision |
| `oakentower-run` | The API no longer builds on it, and the downstream test is gone | Release decision |
| `needs_owned_item` in `shop.chances`, always `false` | oakhall #74 merged and its type without the field | Release decision |
