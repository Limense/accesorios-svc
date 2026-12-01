# Contributing

1. Pick an issue from the board and create a branch: `phase/N-name` or `fix/short-description`.
2. Small commits in Conventional Commits (`feat:`, `fix:`, `docs:`, `chore:`, `test:`), written in English.
3. Before opening the PR:
   ```
   cargo fmt --check
   cargo clippy --all-targets -- -D warnings
   cargo test
   ```
4. Open the PR with the template and link the issue (`Closes #n`).
5. `main` only accepts PRs with green CI.
6. Never commit real store data, phone numbers, photos or secrets.
