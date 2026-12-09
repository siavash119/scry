# 13 — Plugin Specification: `notes` (Local-First Notes & Quick Note Scratchpad)

- **Plugin ID:** `"notes"`
- **Icon:** `"📝"`
- **Role:** Minimal reference plugin demonstrating `PluginCore` + `PluginView`, `DockablePanel`, `UnifiedFeed` projection, and `PrivateTab` isolation with zero network I/O.

---

## 1. Supported Routes & Slug Sanitization

- **Accepted URL / Shorthand Patterns:**
  - `notes://<slug>`
  - `note://<slug>`
  - `note:<slug>`
  - `https://notes.local/<slug>`
  - `http://notes.local/<slug>`
- **Canonical URI:** `notes://<sanitized_slug>` (CLI / `AgentBridge` also recognizes `note:<slug>`).
- **Slug Sanitization:** Lowercase ASCII, keeping only `[a-z0-9-_]`. If the sanitized slug is empty, fall back to `"welcome"`.

---

## 2. On-Disk Storage Schema (JSON)

Notes are stored as pretty-printed UTF-8 JSON files at `<data_dir>/plugins/notes/<sanitized_slug>.json` (not Markdown `.md` files):

```json
{
  "slug": "welcome",
  "title": "Welcome",
  "author": "local",
  "updated_unix": 1700000000,
  "paragraphs": [
    "First paragraph of the note.",
    "[2026-12-09 20:00 UTC] Appended from Quick Note scratchpad"
  ],
  "cross_links": [
    ["design", "Design Notes"]
  ]
}
```

### Fields (`NoteDocument`)
| Field | Type | Description |
|---|---|---|
| `slug` | `string` | Sanitized note identifier |
| `title` | `string` | Human-readable note title |
| `author` | `string` | Author label (default `"local"`) |
| `updated_unix` | `uint64` | Last modification UTC Unix timestamp |
| `paragraphs` | `string[]` | Ordered list of note paragraphs (each rendered as a card/block in the note stream) |
| `cross_links` | `[string, string][]` | Array of `[target_slug, label]` internal note cross-links |

---

## 3. `"quick_note"` Scratchpad Panel

- **Panel Key:** `"quick_note"` (persisted in `shell.json` under `dockable_panels["quick_note"]`).
- **Sidebar Header Action:** Exposes `action_id: "quick_note"`, icon `"📝"`, label `"Quick Note"`.
- **Keybindings:**
  - `toggle_scratchpad`: `Alt+n` (scope: panel `"quick_note"`, `allow_while_input_focused = true`, category `"Quick Note Panel"`). Also toggled by `reply_focused_post` (`q`) when a note tab is active.
  - `submit_composer` (`Ctrl+Enter` / `Ctrl+s`): Commits the current `scratchpad_draft` as a new timestamped paragraph `"[YYYY-MM-DD HH:MM UTC] <draft>"` to the active note, updates `updated_unix`, clears the draft, and persists (if non-private).

---

## 4. `UnifiedFeed` Projection

For each open `notes` tab, `feed_items()` projects one `FeedItem`:
- `id`: `"note:{slug}"`
- `plugin_id`: `"notes"`
- `plugin_badge`: `"📝 Notes"`
- `source_label`: `"notes://{slug}"`
- `author`: `doc.author`
- `title`: `doc.title`
- `body_summary`: `doc.paragraphs[0]` (or empty string)
- `timestamp_unix`: `doc.updated_unix`
- `timestamp_display`: `"t={updated_unix}"`
- `target_url`: `"notes://{slug}"`

---

## 5. Privacy Isolation

- When a note tab has `is_private == true`, its `NoteDocument` is stored **only** in an in-memory `private_notes` map keyed by slug and **NEVER** written to `<data_dir>/plugins/notes/`.
- Opening or editing the `"quick_note"` scratchpad while a `PrivateTab` is active sets `scratchpad_is_private = true`.
- On `AllPrivateClosed`, `private_notes` is cleared and if `scratchpad_is_private == true`, `scratchpad_draft` is wiped and the flag reset.
