# Session 1

```
I am building a desktop application to view and interact with the 4chan.org imageboard.

This application will be written in rust using the dioxus framework.

Some notables features include tree style tab sidebar, auto-archiving viewed threads, reply notifications, quick post form, multiple thread merging, state saving/restoring.

Please view PLAN.md, FEATURES.md, RULES.md, REFERENCES.md, and MILESTONES.md for information. Please work on MILESTONE 1.
```

```
creating a new tab or container should not open a dialog window. Just make a new tab with the name "New tab" or "New container".
```

```
implement drag and drop re-ordering for the tabs and containers. dropping a tab or container on top of another tab should add the tab or container to the tab's children. dropping in-between two tabs should make the tabs siblings.

Add keybinds to increase and decrease indentation.
```

```
i do not see the updated tree structure in the sidebar when i drag and drop tabs/containers
```

```
keybinds work, but dragging and dropping with the mouse still does not.
```


```
proceed to milestone 2: Basic API parsing/modeling of board, catalog, index, thread, post, and archive
```

```
move to milestone 3: Index page viewing with threads and posts
```

```
reread FEATURES.md, RULES.md and proceed to milestone 4: Thread page viewing
```

```
Encountered panic when opening thread on /g/ board thread post #110111460
```

```
When navigating posts using the keybinds in thread view, the post should be scrolled into view
```

```
container tabs should auto-merge all children thread tabs recursively. remove merge thread as an option for a single thread view
```

## bugs
```
if I open two different thread views, the first thread view shows the same as the second thread view even though they should be different threads
```

```
post replies should wrap around to stay inside of post view. example of replies breaking out is OP post #110102416 on thread /g/ #110102416
```

```
the performance is very bad when using keybinds to scroll through large threads (using j/k); it is especially slow when scrolling through merged thread container tabs
```

```
make posts in thread and index view fit width
```

## keybinds
```
ctrl+tab and ctrl+shift+tab from anywhere in the application should go to next and previous tabs
```

```
remove ctrl+tab and ctrl+shift+tab indent and dedent keybinds
```

```
ctrl+tab works for tab navigation but ctrl+shift+tab does not
```

```
j/k when a board or thread view is visible should always select next/prev posts. I shouldn't have to focus the view first.
```

```
refactor keybind handling by having the entire application capture keybinds and send commands/events to views accordingly
```


## bugs
```
reread RULES.md. when switching away from and back to a thread view, the state/position should be saved. The UI shouldn't totally reload like it is now
```

```
keybinds need to send to current active tab, but sometimes the app commands are sent to another tab instead
```

```
scroll posts keybinds not working on merged thread container tabs
```

```
when in board view, keybind 'o' opens currently selected thread.
```

```
keybind 'o' is just opening the top thread of another board view. it's not opening the currently selected thread (selection changes when scrolling with j/k) on the currently viewed board tab
```

```
merged thread container tab not actually merging the posts from all threads
```

## images and images

```
keybind 'e' expands images inline (with original image); fit to width/height of the window
```

```
expanded images should fit width/height of screen
```

```
support webm playback and control
```

```
keybind 'r' should refresh board views. for thread views, keybind 'r' should fetch thread and append new posts, recalculating replies, etc. but does not need to fully reload
```

```
keybind 'o' in board view should open thread (as it already does); keybind 'o' or 'e' in thread view should expand image
```

```
when expanding an image, scroll to fit in view if necessary
```

```
when expanding all images (like with the 'E' keybind) keep the currently selected post in view
```

```
do not animate the scrolling into view when expanding an image inline; just jump to the new scroll position
```

```
clicking no longer works to select posts or expand images
```

## save and load state

```
tree tab state is saved on changes and reloaded on program open
```

```
j/k scrolling should scroll the image in view, but when first scrolling to an already expanded image, it doesn't scroll all the way into view
```

```
after expanding all images inline from the top, when scrolling using keybinds, some already expanded images still don't fully scroll into view. example thread is /g/ Thread #110116199
```

```
mouse wheel scrolling has very bad performance
```

## archive

```
in the archives folder, each thread should be saved in a folder along with its thumbnail and original (that have been downloaded) images and videos
```

```
images are not being saved. also, save the thumbnails in a separate folder in the thread folder
```

```
only save the thread json once in the thread folder; right now it's being saved multiple times
```

```
webm and maybe mp4 originals are not being downloaded
```

```
Use If-Modified-Since when doing your requests to the API. If-Modified-Since reference: https://developer.mozilla.org/en-US/docs/Web/HTTP/Reference/Headers/If-Modified-Since
```

```
gif files originals are not being saved in the archive
```

```
media should load from archive if available
```

```
first playback of gif is sped up; first playback of webm and mp4 sometimes loop before getting to end of video (maybe not fully downloaded yet)
```

```
archive loading of videos not working
```

```
do not create a media server; just use a raw file path like file://
```

# Session 2

```
Please read PLAN.md, RULES.md, REFERENCES.md, FEATURES.md feature 7, MILESTONES.md milestone 5. I am fixing a bug where loading local files from archive when viewing threads does not work. also the thumbnail preview for many media have extra black padding on the right that shouldn't be there.
```

# Session 3

```
read PLAN.md, RULES.md, REFERENCES.md, FEATURES.md, MILESTONES.md. I am fixing some content loading issues. make all posts/media etc content load from load archive. do not have mixed local and remote content
```

```
content still needs to be downloaded from the API endpoints, but it should then be stored locally and viewed from local. data flow is remote API endpoint -> local storage -> local viewing
```

```
refreshing a board view is not updating the index from remote API
```

```
many images and media are not loading especially original versions
```

```
store/retrieve original media from in board view in {board}/{year-month-of-OP}/index/ and thumbnails in another thumbnails folder
```

```
refresh_thread and refresh_index_page should always use If-Modified-Since
```

```
on first run, still many unloaded thumbnails
```

```
refreshing on board page should scroll back to top
```

```
do not block UI control when loading a thread or board view
```

```
some special characters like single quotes not displaying properly example is OP post /g/ #544701222
```

## searching
```
implement search posts feature; keybind '/' or ctrl+f should open search bar on bottom of content view. user can type search query; after they hit enter, go to next result from current selected post.  pressing 'n' or 'N' goes to next and prev search result.
```

```
thread caused non-unwinding panic. aborting. after hitting 'enter' key when searching
```

```
rschan caught panic: PanicHookInfo { payload: Any { .. }, location: Location { file: "src/components/thread_view.rs", line: 1113, column: 17 }, can_unwind: true, force_no_backtrace: false } cannot index into a value of type `&[Post]`
```

```
it's still panicing on line 1115 of thread_view.rs
```

```
keybinds 'n' and 'N' should cycle through search results and wrap around from top/bottom
```

```
'n' and 'N' still do not cycle through all search matches; example is searching 'retar' in /g/ thread #110120075
```

```
the matches are still not cycled through correctly, and the match metrics (1 of 3, 2 of 3, 3 of 3) are still not updated
```

```
once a user presses enter in the search, focus should be put back onto the content. pressing 'n'/'N' should immediately start cycling through the results; currently I have to press Tab once after hitting enter for 'n' and 'N' to start functioning.
```

```
after pressing enter then cycling through searching, first search result post stays glowing like it's selected even when selecting other posts
```

```
search keybind ('/') does not always open up and focus search toolbar from board and thread views
```

```
after switching to another thread view tab, I need to press 'tab' again before '/' opens up the search toolbar. Even after it opens up the search toolbar, it still does not focus the search text field.
```

```
'/' still does not always go to search bottom bar text field when on a board or thread view.
```

## auto thread updater

```
automatically get new posts for threads in threadview every 30 seconds by default. Users can toggle auto thread updater feature.
```

```
if a thread is refreshed while the last post is selected, scroll down to the bottom and select the new last post
```

```
rschan caught panic at [/home/arya/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/dioxus-core-0.7.10/src/diff/iterator.rs:107:17]: assertion `left == right` failed: keyed siblings must each have a unique key
    left: 314
    right: 312
```

```
if OP does not have a subject, make the default tab name be the post body content (use ellipsis if overflow)
```

```
cannot manually rename tabs
```

```
ctrl equals / ctrl minus keybinds should increase and decrease text size for all post card text
```

```
text scaling settings should be saved/reload
```

```
auto select last post and scroll to bottom on active thread view on refresh (both manual and automatic) if scroll wheel at the bottom or last post is selected is not working
```

```
the reply posts in the board tab should also follow the text scaling settings
```

```
store and display flags from local
```

```
auto follow on refresh only does so if there are new posts
```

## remove set timeouts; improve messaging/signaling
```
try to remove as many of the setTimeout calls as possible and use better messaging/signaling instead. start with the setTimeout calls in the next/prev tab keybinds
```

```
getting an error when loading mp4 from /g/ thread #110132357 OP post
```

```
the mp4 from /g/ thread #110132357 OP post has correctly downloaded to the archive but is still getting an error when viewing. it's looping after just a few frames
```

```
many mp4 are still erroring in the view even though the original file and the downloaded file in archive is fine. console is giving error: INLINE VIDEO ERROR:3"Media failed to decode: Failed to send data for decoding"
```

```
do not alter the original files at all; just fix the playback. the video files are fine
```

```
mp4 files still don't play; webm fails stay buffering forever. the media files used to play just fine. we don't need to change the original files at all or in memory
```

# Session 4

## media playback
```
I am fixing the media playback for mp4 and webm files. currently they download fine to the archive and I have no issues playing them back on my machine. but in the app thread view, board view, etc, the playback freezes, crashes the program, loops incorrectly, etc. there are many problems. please simplify the playback and make it the inline playback of media work
```

```
when a thread is updated; check if any posts have been deleted since the last update but do not remove them; add new posts and update the archived json of the thread accordingly.
```

```
videos on first play loop once after just a few seconds even though there is more video to play
```

## downloading
```
log all web requests to console
```

```
only download original image if expanded
```

```
background tabs should also auto update
```

```
unread posts badge should update/clear accordingly
```

```
board views should not auto refresh
```

```
some video files loop early on first playthrough when they shouldn't even when the local file is completely correct and can play all the way through. one example is /wsg/ thread #6244233 OP post
```

# Session 5
## porting to Iced

```
i am porting this entire application over to Iced. Iced book: https://book.iced.rs/ Iced doc: https://docs.iced.rs/iced/ and removing all dependencies on dioxus. Keep all styling, keybinds, and functionality, UI/UX, etc as much as possible.
```

```
none of the keybinds are working.
```