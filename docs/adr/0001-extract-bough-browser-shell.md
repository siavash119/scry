# Extract Bough Browser Shell into Cargo Workspace Crates (`bough-core` and `bough-iced`)

We are extracting `rschan`'s Tree Style Tab browser UI — multi-window `TabTree` management, cross-window drag-and-drop and tear-off, `Container` folders, `PrivateTab` and `PrivateWindow` history isolation, per-tab `RouteHistory` (`◀`/`▶`), sidebar address bar, and bottom `SearchBar` — into two domain-agnostic workspace crates under `crates/`: `bough-core` (zero-GUI model, session serialization, and keybinding engine) and `bough-iced` (`iced` multi-window `BrowserShell<H>`, `BrowserHost` trait, composable `ViewRouter` / `ViewPlugin` adapter, and `AppPalette` / `Toolbar` / `PageLayout` primitives).

Splitting `bough-core` from `bough-iced` preserves a compiler-enforced zero-GUI seam for headless CLIs and domain tests, while parameterizing `BrowserShell<H>` over a typed `BrowserHost` trait with a first-class `ViewRouter` adapter gives single-domain applications like `rschan` zero-`dyn` ergonomics and still lets multi-purpose browsers compose independent third-party view plugins in one window.

## Consequences

- `bough-core` uses a clean, domain-neutral session JSON schema (`ShellTabKind<R>`, `TabBadge`, and `RouteHistory`) without legacy `rschan` `tab_tree_session.json` wire-compatibility shims.
- `Blank` and `Container` are first-class shell tab kinds with built-in default views in `bough-iced`, while `BrowserHost` allows host applications like `rschan` to override `Container` rendering with `ContainerMergedView`.
- `crates/bough-iced/examples/multi_view.rs` serves as a second, non-imageboard adapter exercising `ViewRouter` alongside `rschan`.
