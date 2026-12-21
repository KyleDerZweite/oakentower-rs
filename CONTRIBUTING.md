# Contributing

Start with the [README](README.md) and follow the [Code of Conduct](CODE_OF_CONDUCT.md).
For a security concern, use the [private reporting instructions](SECURITY.md).

## Propose a change

Search existing issues first. For a bug, include a minimal reproduction and
the version you tested. For a feature, describe who needs it and give an
example of success. Discuss changes to public interfaces before implementing them.

## Submit a pull request

1. Create a branch from the default branch in your checkout or fork.
2. Keep the change focused. Update examples when behavior changes and add
   a regression test when fixing a bug.
3. Run the checks documented in the README. For documentation changes,
   preview the Markdown and follow changed links.
4. Link the issue, describe the result and list the commands you ran.
   Identify any checks you skipped and explain why.

Remove private data from logs and screenshots. Review all generated changes
before submitting them. You are responsible for the complete diff.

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
