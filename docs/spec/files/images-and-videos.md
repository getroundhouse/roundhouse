# Images and videos

An image, an SVG drawing or a video opened from All files shows as itself in the file tab. So a screenshot, a diagram or a recording an agent made can be looked at without leaving the app.

- **An image shows as itself, as big as it is, or smaller to fit the tab, never bigger.** At the right end of the file bar, it says what kind of image it is, its width and height in pixels, and how big a file it is. Roundhouse tells the kind from the first bytes of the file, not from its name, so a screenshot saved without `.png` still shows. An image can be a much bigger file than a text file before it's too big to show. A GIF holds still on its first frame.

  **An image opened from All files.**

  ![An image opened from All files](../screens/image-opened.png)

- **An SVG drawing shows as its picture, as an image does, at the size it says it is.** So a diagram or an icon an agent drew is seen as it's drawn. It's drawn at twice that size, so it stays sharp on a high-resolution screen. The file bar says what it is, as it does for an image, and has the switch to its source that `files.md` describes. A file is a drawing when its name ends in `.svg`, in capitals or not. One that can't be drawn, such as one whose width is 0, shows only as its lines. If the drawing refers to another file, such as an image beside it, that file isn't drawn, just as in a drawing a reply links to.
- **A WebM video in VP8, or VP9 in 8 bits, plays in the tab, as one in a reply does.** It shows its first frame until it's played. It's as big as it is, or smaller to fit the tab with the player's controls under it, and never bigger. At the right end of the file bar, it says what kind it is, its width and height in pixels, how long it is and how big a file it is. Roundhouse tells the kind from the first bytes of the file, as it does an image's. A long video starts playing before all of it has arrived from the hub.

  **A recording opened from All files.**

  ![A video opened from All files](../screens/video-opened.png)

- **Any other video, such as an MP4, a QuickTime movie or a WebM the app can't play, says what it is, with Open in system player.** It says its kind and size, and its width, height and length when the file records them. The button opens the video in the app the system plays videos with. Roundhouse plays only WebM, and the system's player plays the rest.
- **A video for the system's player is opened where it is when it can be, and as a copy otherwise.** It's opened where it is when the hub and the workspace's worker are both on this machine, and the video's name ends in the extension for its kind, such as `.mp4`. The name has to say the kind, since the system picks the app to play it by its name. Otherwise a copy is read from the hub first, and named with the extension for its kind. The copy is kept in the system's temporary files until another copy is opened.
