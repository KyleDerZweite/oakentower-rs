# Domain notes

Domain knowledge for interpreting and updating catalog records in this
repository.

## Assumptions

Working assumptions used when updating records from partial sources (for
example patch notes without full star-tier breakdowns). Verify against the game
whenever possible. The following assumptions apply to numeric fields in
`star_stats` relative to star level `0`. They do not apply to numbers in
ability text. Check only fields present on the item and flag partial coverage
across star levels for review.

- Item `cooldown` and `charges` do not change with star level (`x1`).
- Standard item `cost` scales by `x3`, `x6`, and `x12` at star levels `1`, `2`,
  and `3`.
- Standard item `damage`, `multicast`, `crit`, `shield`, `burn`, `heal`,
  `bleed`, `poison`, and `shock` scale by `x2`, `x4`, and `x8` at star levels
  `1`, `2`, and `3`.
- Every themed pack (all packs except `neutral`) contains exactly `9` standard
  `shop_pool` items; additional entries are `Cursed`, `Forged`, or `Special`
  items.
