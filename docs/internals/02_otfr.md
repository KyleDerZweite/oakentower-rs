# OakenTower Fight Record

OTFR is the exchange boundary between the capture and fixture builder in
oakentower-re and the replay tester in oakentower-rs. The first independently
captured baseline will determine the on-disk format.

Following [MCFR](https://github.com/qbisi/mechcore/blob/HEAD/docs/spec/mcfr/mcfr.md),
keep starting state, ordered observations and final settlement distinct. A
record needs enough provenance to resolve the exact game data and RNG state.
Compare the earliest observable divergence before interpreting the result.
