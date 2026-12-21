<p align="center"><img src=".github/readme/hero.webp" width="100%" alt="A single seedling in a freshly planted bed beside a turquoise watering can" /></p>

<h1 align="center">Plot</h1>

<p align="center">Turn a project brief into a first change you can test.</p>

<p align="center">
  <a href="https://github.com/KyleDerZweite/plot/generate"><strong>Use this template</strong></a> ·
  <a href="#quick-start">Quick start</a> ·
  <a href="AGENTS.md">Agent handoff</a> ·
  <a href="https://github.com/KyleDerZweite/garden">Garden</a> ·
  <a href="SECURITY.md">Security</a>
</p>

## Quick start

1. Write down who will use the project and one result they can verify.
2. Select **Use this template** and create a repository. Open a Project brief issue there.
3. Give your agent the issue and the [handoff](AGENTS.md). Review the first PR against the outcome.

The template includes community policies, issue forms and a pull request template.
The CI workflow runs `just setup check-all` once the project has a root `justfile`.
Choose language-specific tools when you know what the first test requires.

## First change

Replace the template images and links with a working example. Add the root
`justfile` and remove the bootstrap guards in CI. Use uv with a pinned
`.python-version` for Python, or fnm with a pinned `.node-version` for Node.
Configure Dependabot for the chosen ecosystem. Review the security contact,
license, accessibility notes and issue forms before publishing.

## Community

[Contributing](CONTRIBUTING.md) · [Code of Conduct](CODE_OF_CONDUCT.md) ·
[Support](.github/SUPPORT.md) · [Accessibility](ACCESSIBILITY.md) ·
[Security](SECURITY.md)

## License

[MIT](LICENSE) is the default. Review the license, copyright notice and
private reporting channels before publishing a project based on Plot.
