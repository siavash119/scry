# scry (`scry`, `scry-chan`, & `scry-x`) — Agent Context (`AGENTS.md`)

15-crate Rust workspace for **`scry`**, a multi-window Tree Style Tab desktop browser and offline-first archiver supporting pluggable frontends (`iced` `0.15-dev` default; optional `egui` `0.38` via `wgpu`/`glow`) and modular plugins (`chan`, `x`, `reddit`, `rss`, `hn`, `forum`, optional `notes`), plus thin standalone `scry-chan` and `scry-x` binaries. See [`docs/impl/rust-workspace.md`](docs/impl/rust-workspace.md) for the full 15-crate map, Cargo features, and `scry-core` → `scry-plugin-sdk` → `scry-runtime` → `scry-{iced,egui}` seam boundaries.

---

## 1. Context Pointers

Read the target document when your task matches its trigger:

- **Writing or reviewing production/test code:** Read [`CODING_STANDARDS.md`](CODING_STANDARDS.md) for zero-panic rules, cross-toolkit isolation, endpoint/archive routing, screenshot fidelity, `TestSandbox` isolation, and `docs/spec/` + `docs/impl/` anti-drift rules.
- **Portable behavior, schemas, protocols, keybinds, & UI contracts (`docs/spec/`):** Read [`docs/spec/README.md`](docs/spec/README.md) (`01`–`15`). **Mandatory Anti-Drift Rule:** Any change to observable behavior, SQLite DDL, JSON schemas, wire protocols, keybindings, or UI layout invariants **MUST** update the corresponding `docs/spec/*.md` file(s) in the same commit (enforced by `docs_spec_suite_completeness_and_anti_drift_guard` in `tests/workspace_hygiene_and_arch_guards.rs`).
- **Rust workspace, `iced`, `egui`, & OS implementation details (`docs/impl/`):** Read [`docs/impl/README.md`](docs/impl/README.md) (`rust-workspace.md`, `new-plugin-guide.md`, `iced.md`, `egui.md`, `platform-os.md`). When building a new plugin, follow [`docs/impl/new-plugin-guide.md`](docs/impl/new-plugin-guide.md).
- **Naming domain concepts or recording architectural trade-offs:** Read [`GLOSSARY-MAP.md`](GLOSSARY-MAP.md), [`GLOSSARY.md`](GLOSSARY.md), per-plugin `GLOSSARY.md` files, [`docs/adr/`](docs/adr/), [`docs/research/`](docs/research/), and [`docs/agents/domain.md`](docs/agents/domain.md).
- **Tracking or triaging local issues under `.scratch/`:** Read [`docs/agents/issue-tracker.md`](docs/agents/issue-tracker.md) and [`docs/agents/triage-labels.md`](docs/agents/triage-labels.md).

---

## 2. Build & Verification Commands

Run from the repository root (the pre-commit hook runs workspace `clippy --all-targets --all-features`, `scry-iced`/`scry-egui` `--lib` unit tests, and root `--all-features` tests):

```bash
# Mandatory verification before completing any code task (0 warnings, 100% passing tests)
cargo clippy --locked --workspace --all-targets --all-features -- -D warnings
cargo test --locked --workspace --all-features
cargo test --locked --no-default-features

# Primary release builds & frontend/plugin checks (`--help` lists all CLI/MCP subcommands)
cargo build --release                                                             # Default: iced + chan + x + reddit + rss + hn + forum
cargo check --no-default-features --features "egui,chan,x,reddit,rss,hn,forum"
cargo check --no-default-features --features "egui-glow,chan,x,reddit,rss,hn,forum"
cargo run -- --help
```

---

## 3. External References

- **4chan API:** https://github.com/4chan/4chan-API
- **4chan X Userscript:** https://github.com/ccd0/4chan-x
- **Kuroba-Experimental:** https://github.com/K1rakishou/Kuroba-Experimental
- **8chan.moe / LynxChan Protocol Research:** [`docs/research/8chan-moe.md`](docs/research/8chan-moe.md)
- **X Web-Session GraphQL & Trends Research:** [`docs/research/x-browsing-and-posting.md`](docs/research/x-browsing-and-posting.md)
