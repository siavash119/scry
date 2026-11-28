# Glossary Map

## Contexts

- [Bough](./crates/bough-core/GLOSSARY.md): general-purpose multi-window Tree Style Tab browser shell, navigation history, privacy isolation, unified settings, and multi-plugin routing
- [ChanPlugin / rschan](./GLOSSARY.md): offline-first desktop imageboard plugin, post stream renderer, and local media archiver packaged either inside the multi-plugin Bough shell or as the standalone `rschan` application
- [XPlugin](./crates/bough-plugin-x/GLOSSARY.md): personal-session desktop X (`x.com`) browsing, publishing, and two-tier local cache/archiver plugin packaged inside the multi-plugin Bough shell

## Relationships

- **Bough → Plugins (`ChanPlugin`, `XPlugin`, etc.)**: Bough owns the multi-window browser shell (`BrowserShell`, `ShellCore`, `ShellProfile`, `TabTree`, `PrivateTab`, `PrivateWindow`, `CookieStore`, `AccessCookie`, `AccountCookie`, `MediaStore`, `RouteHistory`, `NavAction`, `TabBadge`, `FeedItem`, `VirtualStream`, `UniversalCard`, `CardWidthMode`) and dispatches URL routing, per-tab state, isolated per-plugin cookie and browser-clearance management, scoped keybindings, declarative settings sections, and `PluginView` rendering across registered `ViewPlugin`s (`PluginCore` + `PluginView`) through `ViewRouter`.
- **`ChanPlugin` → Bough**: `ChanPlugin`'s `PluginCore` claims imageboard URLs (Board, Catalog, Thread, Archive), owns `TabSession`, `ChanRepository`, `ChanSite`, `ArchiveStore`, `ChanSettingsSection`s, and `FeedItem` / homogeneous `Container` merged stream projections, and maps unread, `(You)`, and dead-thread states onto `TabBadge`, while its `PluginView` specializes `VirtualStream` and `UniversalCard` into `PostStream`, `PostCard`, and `PostScreenshot`; `rschan` packages `BrowserShell` with a single-plugin `ShellProfile` locked to `ChanPlugin`.
- **`XPlugin` → Bough**: `XPlugin`'s `PluginCore` claims X (`x.com` / `twitter.com`) URLs (`ConversationThread`, `Timeline`, `UserProfile`, `Search`, `Bookmarks`, `List`, and Trends), authenticates via isolated `CookieStore` browser-session `AccountCookie`s with unauthenticated guest fallback, owns `XDraft` composition, `RollingCache` and `PinnedArchive` persistence, and `FeedItem` projections, while its `PluginView` specializes `VirtualStream` and `UniversalCard` into `XStream` and `XCard` across `bough-iced` and `bough-egui`.
