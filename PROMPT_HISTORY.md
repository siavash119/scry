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