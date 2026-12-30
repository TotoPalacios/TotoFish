# TotoFish Project Rules

## Versioning (`vX.Y.Z`)
Follow Semantic Versioning for every release of TotoFish:

| Number | Meaning | When it changes |
|---|---|---|
| `X` (Major) | Breaking changes | Changes that may break compatibility with previous versions (e.g. incompatible SQLite schema or data format changes). |
| `Y` (Minor) | New features | Adds functionality while maintaining backward compatibility (resets `Z` to `0`). |
| `Z` (Patch) | Bug fixes | Fixes bugs or security issues without adding breaking changes or new features. |

Release checklist:
- Update `version` in `desktop/Cargo.toml` before committing and pushing a release to `main` (and let `cargo test` / `cargo build` update `desktop/Cargo.lock`).
- `.github/workflows/ci.yml` reads `version` from `desktop/Cargo.toml` and publishes GitHub Release `v<version>` automatically on push to `main`.

## Desktop Build & Content Guardrails
- Keep `desktop/` compiling with zero warnings under `RUSTFLAGS="-D warnings"`.
- Keep SQLite schema updates additive and backward-compatible whenever possible; bump `X` only for breaking migrations.
- Never use em dashes or en dashes in code comments, UI copy, docs, or commit messages; use standard ASCII hyphens (`-`).
- Do not add third-party platform names, credits, attributions, citations, or external links in `desktop/src/academy/`, `desktop/src/ui/academy/`, or `desktop/tests/academy_tests.rs`.

## Git Workflow
- Always commit and push changes to `main` when done unless the user explicitly tells you not to commit or push.
- Use lowercase commit messages.

## Codebase Knowledge Graph
- Read `graphify-out/GRAPH_REPORT.md` first (or run `graphify query`, `graphify path`, `graphify explain` against `graphify-out/graph.json`) before broad `rg` scans or reading large files.
- To refresh the graph locally with zero LLM cost after code changes, run `graphify update .` (or `graphify extract . --code-only --cargo && graphify cluster-only .`).
