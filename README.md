<p align="center"><img src="icon.png" width="144" alt="" /></p>
<h1 align="center">Oaken Tower RS</h1>
<p align="center">Shop and combat simulation in Rust</p>
<p align="center"><a href="LICENSE">AGPL v3</a> · <a href="CONTRIBUTING.md">Contributing</a> · <a href="CLA.md">Contributor agreement</a></p>

A pure Rust simulator for Oakentower with a WebAssembly target. The DPS finder will compare builds using deterministic evaluation and search algorithms such as Monte Carlo tree search (MCTS), without trained models.

## First milestone

Start with a fixed combat scenario and verify damage per second over a known duration. Then model shop actions as state transitions. The long-term goal is to play a full run step by step through the same API.

Run `cargo test` to check shop rarity odds and scheduled Luck gains. These rules match the previous simulator model and still need validation against the game.

## License

[GNU AGPL v3](LICENSE) (AGPL-3.0-only).

## Contributions

The maintainer may relicense accepted contributions. See the [one-time CLA](CLA.md)
and [contributor labels](CONTRIBUTING.md#contributor-labels).
