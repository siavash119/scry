# Glossary Map

## Contexts

- [Bough](./crates/bough-core/GLOSSARY.md): general-purpose multi-window Tree Style Tab browser shell, navigation history, privacy isolation, unified settings, and multi-plugin routing
- [ChanPlugin / rschan](./GLOSSARY.md): offline-first desktop imageboard plugin, post stream renderer, and local media archiver packaged either inside the multi-plugin Bough shell or as the standalone `rschan` application

## Relationships

- **Bough → Plugins (`ChanPlugin`, etc.)**: Bough owns the multi-window browser shell (`BrowserShell`, `ShellProfile`, `TabTree`, `PrivateTab`, `PrivateWindow`, `RouteHistory`, `NavAction`, `TabBadge`, `FeedItem`, `VirtualStream`, `UniversalCard`, `CardWidthMode`) and dispatches URL routing, per-tab state, scoped keybindings, plugin settings sections, and view rendering across registered `ViewPlugin`s through `ViewRouter`.
- **`ChanPlugin` → Bough**: `ChanPlugin` claims imageboard URLs (Board, Catalog, Thread, Archive), specializes `VirtualStream` and `UniversalCard` into `PostStream` and `PostCard`, projects `FeedItem`s and homogeneous `Container` merged streams, contributes imageboard settings and filters, and maps unread, `(You)`, and dead-thread states onto `TabBadge`; `rschan` packages `BrowserShell` with a single-plugin `ShellProfile` locked to `ChanPlugin`.
