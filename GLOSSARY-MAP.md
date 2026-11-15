# Glossary Map

## Contexts

- [Bough](./crates/bough-core/GLOSSARY.md): general-purpose multi-window Tree Style Tab browser shell, navigation history, privacy isolation, and pluggable view routing
- [rschan](./GLOSSARY.md): offline-first desktop imageboard client, post stream renderer, and local media archiver built on Bough

## Relationships

- **Bough → rschan**: Bough owns the multi-window browser shell (`BrowserShell`, `TabTree`, `PrivateTab`, `PrivateWindow`, `RouteHistory`, `NavAction`, `TabBadge`) and delegates domain URL routing, tab state, and view rendering to `rschan` through `BrowserHost`.
- **rschan → Bough**: `rschan` supplies imageboard routes (Board, Catalog, Thread, Archive), overrides Container tab rendering with merged chronological thread streams, and maps unread, `(You)`, and dead-thread states onto `TabBadge`.
