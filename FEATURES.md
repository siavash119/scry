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