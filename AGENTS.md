# PLAN

- I am building a desktop application to view and interact with the 4chan.org imageboard.
- This application is written in rust using the dioxus framework.
- Some notables features include tree style tab sidebar, auto-archiving viewed threads, reply notifications, quick post form, multiple thread merging, state saving/restoring.

# MILESTONES

1. Basic UI built with Dioxus. Tree style tab sidebar on left and navigation bar on top. Able to add empty container/parent tabs.
2. Basic API parsing/modeling of board, catalog, index, thread, post, and archive.
3. Index page viewing with threads and posts
4. Thread page viewing
5. Local thread archive
6. thread/post filtering and searching

# RULES

1. Program should never crash
2. Reference API is https://github.com/4chan/4chan-API, but make loading endpoints from other sites possible
3. All viewed boards and threads should be saved to and loaded from the local system in a user-defined directory
4. Should have keybinds for all major app commands like viewing, expanding, posting, navigating, searching, filtering, etc.
    1. use vim style keybinds as much as possible
    2. Keybinds should be caught by the entire application and send events/commands accordingly to different views
5. All endpoints and functions should have an associated test with reference data saved in the repo
6. Only update UI or reload pages when necessary
7. Write reports of all work completed in progress_reports folder

# FEATURES

1. API parsing, loading, saving, and viewing
    1. complete parsing of all endpoints from https://github.com/4chan/4chan-API
        1. Endpoints
        2. Media and static content
        3. archive
        4. baords
        5. catalog
        6. index
        7. threads
    2. Complete parsing of all endpoints from https://github.com/andrewmd5/8chan/
        1. Make adding more sites and similar site endpoints flexible

2. UI made from Dioxus includes
    1. Tree style tabs sidebar
    2. able to have multiple windows open
    3. keybinds both global and local
    4. save and reload state

3. Catalog view
    1. open and view a board catalog
    2. can click to open thread

4. Board view
    1. open and view a board
    2. can click to open thread

5. Thread view
    1. All posts and images
    2. WebM video playback and keyboard controls (autoplay, loop, native controls, mute, pause/play)
    3. Able to view just posts with images
    4. Able to view all images like a gallery
    5. Auto thread updater

6. Merged container view
    1. Able to merge multiple threads into a new thread view
    2. posts are sorted by timestamp

7. Archive view
    1. Can view and open previously opened threads saved in original JSON format with original and thumbnail images

8. posting
    1. can post to the website using a floating post form entry
    2. able to solve the captcha
        1. manually
        2. with captcha solver integration

9. filtering
    1. persistent post filter settings based on regex on different fields
        1. thread number
        2. name
        3. tripcode
        4. subject
        5. image hash
        6. image size
        7. image title
        8. post content
        9. flag
        10. only OP option per filter
    2. show how many posts are hidden

# REFERENCES

- 4chan API: https://github.com/4chan/4chan-API
- 4chan X user-script: https://github.com/ccd0/4chan-x
- Dioxus learn: https://dioxuslabs.com/learn/0.7/
- Dioxus doc: https://docs.rs/dioxus/latest/dioxus/