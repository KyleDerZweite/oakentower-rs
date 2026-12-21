<p align="center">
  <img src="logo.png" width="144" alt="oakentower-data logo" />
</p>

<h1 align="center">oakentower-data</h1>

<p align="center">OakenTower game data and main sprites.</p>

<p align="center">
  <a href="data/items/README.md"><strong>Items</strong></a> ·
  <a href="data/potions/README.md">Potions</a> ·
  <a href="data/chest/README.md">Chests</a> ·
  <a href="data/presents/README.md">Presents</a> ·
  <a href="data/slots/README.md">Slots</a> ·
  <a href="data/perks/README.md">Perks</a> ·
  <a href="data/encounters/README.md">Encounters</a> ·
  <a href="data/packs/README.md">Packs</a> ·
  <a href="data/candy/README.md">Candy</a> ·
  <a href="data/status-effects/README.md">Status effects</a> ·
  <a href="data/tags/README.md">Tags</a> ·
  <a href="data/rarities/README.md">Rarities</a> ·
  <a href="data/locales/README.md">Locales</a> ·
  <a href="data/build-codes/README.md">Build codes</a> ·
  <a href="docs/README.md">Docs</a> ·
  <a href="PATCH-NOTES.md">Patch notes</a>
</p>

## Versions

[GAME_VERSION](GAME_VERSION) identifies the snapshot currently stored on `main`
(not necessarily the newest game release). Older snapshots live in Git tags.
Use `git tag --list 'game/*'` to find a patch, then read a record with
`git show game/<version>:data/items/voidspike/data.json`. Tags are immutable;
post-tag data corrections for the same game version use a revision suffix such
as `game/<version>-r2`.

See [PATCH-NOTES.md](PATCH-NOTES.md) for the formatted changelog and patch
history.

## Fix a record

1. Compare the version you observed with [GAME_VERSION](GAME_VERSION).
   If they differ, mention that in an issue before changing the current data.
2. Open the record on GitHub and choose **Edit this file**. Change only the
   affected fields in `data.json`. Keep the ID, GAME_VERSION and original
   locale files unchanged.
3. Review the diff. Choose **Create a new branch** when committing the edit,
   then open a pull request. Include the old and new values, the observed
   version and how a reviewer can reproduce the result.

For an **item**, match the star level. For example, check `star_stats["2"].damage`
in [Voidspike](data/items/voidspike/data.json) for two-star damage. Account
for buffs before changing a value. Base stats and cost live in `star_stats["0"]`.

For a **present**, check whether the reward belongs in `base_pool` or
`conditional_additions`, as in [Blue Present](data/presents/blue_present/data.json).
Keep pool order and duplicates intact. One opening can show an offer but
cannot establish its probability.

Working locally? Validate the edited file and review its diff before opening
the PR. Substitute the path you changed.

```sh
python3 -m json.tool data/items/voidspike/data.json
git diff -- data/items/voidspike/data.json
```

If you only know that something looks wrong, open an issue with the record ID,
game version and observation. Keep raw extractions and private evidence out
of issues and pull requests.

## Contributing

If your wiki, simulator, or tool hits a wrong or missing record, fix it upstream
here instead of keeping a private copy. Humans and coding agents can start with
a reproducible report or a focused patch. See [CONTRIBUTING.md](CONTRIBUTING.md),
[AGENTS.md](AGENTS.md) and [working with records](docs/operations/00_development.md).

## License

**Sprites and other in-game assets © Bocary.** We do not own the original
game data or assets. Their inclusion here grants no permission to reuse or
redistribute them. Obtain permission from the relevant rights holder unless
your use is otherwise permitted by law.

[CC BY-NC 4.0](LICENSE) applies only to original contributions we have the
right to license, such as our annotations, documentation and any protectable
selection or arrangement of the collection. It excludes underlying game
content and other third-party material. We claim no exclusive rights in facts.

When reusing covered material, credit the oakentower-data contributors,
link to [the source](https://github.com/KyleDerZweite/oakentower-data) and
[the license](https://creativecommons.org/licenses/by-nc/4.0/), retain
applicable notices and indicate changes. Use must be noncommercial.
