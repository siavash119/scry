# Glossary — `ForumPlugin`

- **ForumPlugin**: The multi-engine desktop forum browsing and two-tier SQLite archiving plugin (`plugin_id = "forum"`) hosted inside Scry.
- **ForumSite**: A registered forum instance (`site_id`, `name`, `base_url`, `engine`, `cookie_prefix`, optional custom route prefixes, and enabled flag) whose URLs are claimed by `ForumPlugin`.
- **ForumEngine**: The pluggable protocol and HTML/API adapter boundary allowing distinct forum software families to share `ForumPlugin`'s store, views, and settings.
- **XenForo2Engine**: The first `ForumEngine` implementation, parsing standard XenForo 2.x HTML pages (`forum_list`, `forum_view`, `whats_new_posts`, `thread_view`, `member_view`) and supporting both standard (`/forums/`, `/threads/`, `/members/`) and short route-filter (`/f/`, `/t/`, `/m/`) paths.
- **ForumRoute**: A normalized navigation target claimed by `ForumPlugin`: `SiteIndex`, `Subforum`, `WhatsNew`, `Thread`, or `Member`.
- **ForumCategory**: A top-level grouping of `Subforum`s on a `ForumSite`'s `SiteIndex`.
- **Subforum**: A topic section within a `ForumSite` containing a paginated list of `ForumThread`s (distinct from `ChanPlugin`'s `Board`).
- **ForumThread**: A multi-page discussion topic within a `Subforum`, composed of chronologically ordered `ForumPost`s.
- **ForumPost**: An individual message within a `ForumThread`, carrying author metadata, timestamp, rich text, optional `PostQuote`s, inline media attachments, and third-party media embeds.
- **PostQuote**: A structured quote inside a `ForumPost` referencing an earlier post by `source_post_id` (parsed from XenForo `data-source="post:<id>"`).
- **PostReplyGraph**: The directed backlink map derived from `PostQuote`s across loaded pages of a `ForumThread`, powering `▸ N replies` pills and recursive inline reply nesting inside parent `UniversalCard`s.
