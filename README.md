# rschan

rschan is a 4chan browser and local archiver. I wrote it to learn rust and try llm coding workflows.

## Features

- browsing
- local archive
- merged thread containers
- vim-like keybinds
- dark/light/custom theming
- 4chan X compatible post filters

## Building

`cargo build --release`

## Running

`./target/release/rschan # or move this bin to wherever`

`./target/release/rschan download {thread url}`

## TODO

- posting
- support more image boards

## Tips

- `g/catalog` in the URL bar goes directly to the catalog
- `ctrl+g`, middle-click, or ctrl-click opens a thread in the background (blinks in tab tree if already open)
- `ctrl+shift+t` opens a container tab; all child thread posts are chronologically merged
- `j` / `k` selects next/prev post
- `c` expands/collapses root comment replies; `C` (`Shift+c`) expands/collapses focused sub-replies
- `J` / `K` steps through nested reply trees;
- `o` expands media inside nested posts; `O` visits post
- `ctrl+o` / `ctrl+i` (or mouse Back/Forward buttons) navigates backward and forward in the jump list
- Right-click on `>>123456` quote jumps to post; left-click inlines and nests it
- `i` toggles images-only mode; `v` toggles full thread gallery grid
- `s` cycles catalog sort order (Bump, Date, Replies, Images)
- `/` opens in-page search bar (`n` next match, `N` previous match)
- `ctrl+f` focuses the filter input
- `ctrl+l` focuses the URL bar
- `ctrl+]` / `ctrl+[` indents or outdents a tab in the sidebar tree; `F2` renames it
- `ctrl+shift+a` opens local archive explorer; in archive view: `B` expands board dropdown, `R` rescans archive, `F` filters full media
- `ctrl+,` opens settings (themes, storage paths, keybinds, and filters)

## License

This project is licensed under the [GNU General Public License v3.0 or later](LICENSE) (`GPL-3.0-or-later`).