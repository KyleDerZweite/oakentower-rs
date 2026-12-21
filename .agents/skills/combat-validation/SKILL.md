---
name: combat-validation
description: Validate one Oakentower combat mechanic, review OTFR fixtures, or diagnose a replay mismatch in oakentower-rs.
---

# Combat validation

1. Name one observable change and its boundary. Examples include an activation on the last tick, an extra RNG draw, or damage absorbed by a shield. Keep unrelated mechanics fixed.
2. Identify the oracle. Synthetic records test determinism. A pinned legacy model tests compatibility. A captured fight supports only the observed game build and inputs. Record the evidence path and revision in the validation report. Never infer game fidelity from matching totals.
3. Check [OTFR](../../../docs/internals/02_otfr.md) and the target GAME_VERSION. Resolve the exact oakentower-data tag, including any correction suffix. Capture and fixture building belong in oakentower-re. Without an independent baseline, limit validation to unit tests and report the evidence gap. Never generate expected fixtures from this simulator.
4. Isolate one rule. Test immediately before, at and after its boundary. For a captured replay, run twice from the same state. Compare tick, event order, RNG draws, state changes and settlement wherever observed. Check that changing one observation in memory fails even if totals match.
5. On divergence preserve the original capture. Report the first differing event, expected and actual values, preceding state and draw count. Distinguish missing observations from a match.
6. Run the [workspace checks](../../../docs/operations/00_development.md) sequentially. Report the evidence class, checks performed and unsupported behavior. A WASM build only checks compilation.
