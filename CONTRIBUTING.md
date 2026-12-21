# Contributing

Start with the [README](README.md) and follow the [Code of Conduct](CODE_OF_CONDUCT.md).
For a security concern, use the [private reporting instructions](SECURITY.md).

## One problem per pull request

Search existing issues and PRs first. Link the issue or provide the smallest
reproduction you can. Discuss new features and public API changes before
building them. Keep unrelated cleanup separate.

## Show the result

For a simulator change, include a synthetic input, seed where relevant,
expected result and observed result. Add a deterministic regression test.
Run the relevant [README checks](README.md), report what you observed and
explain any skipped checks. Attach review-only evidence to the PR. Remove
secrets, private paths and identifying details from logs and attachments.
Keep the branch mergeable and respond to review feedback.

## Agent-assisted changes

You are responsible for the complete diff. Review generated work and verify
it yourself. Follow the [agent instructions](AGENTS.md#pull-requests) for
attribution and review replies. Accept the CLA personally.

## Contributor labels

Post the exact [CLA statement](CLA.md#acceptance) as a standalone comment on
your first PR. This removes `cla:unaccepted` from that PR. Once it merges,
the same account is recognized on other PRs in this repository. An unmerged
PR cannot establish acceptance for another PR. Keep the comment intact.
The check uses the GitHub account ID and the comment timestamp at merge.
Editing or deleting the comment can invalidate the record.

Trust is independent. The owner can add `github:username` to
[the trust list](.github/VOUCHED.td) on main to switch open PRs from
`vouch:unvouched` to `vouch:trusted`. Remove the entry to revoke trust.
Review entries when usernames change. A merge never grants trust.

Labels are advisory. Maintainers must verify acceptance before merging,
including for co-authors, who are outside the automated PR author check.
Owner and bot PRs are skipped. The original PR comment is the only
acceptance record. No separate signature database is maintained.
Run **Contributor labels** manually to refresh all open PRs.
