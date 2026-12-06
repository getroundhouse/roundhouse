# Changed images

A changed image is compared as pictures, rather than as git's line saying the file differs, so you can see what an agent changed in a screenshot or a diagram. A changed file that isn't text and isn't an image says so.

- **A changed image shows as it was at the base, as Before, and as it is in the worktree, as After.** An image the branch adds shows only After, and one it removes shows only Before. An image Git LFS keeps shows as itself, rather than as the pointer git holds in its place. That needs git-lfs installed where the workspace's worker runs, as holding the image in the worktree does.
- **Any other file that isn't text says so on each side, and takes no comments.** Each side says `This file isn't text, so it can't be shown`, as such a file opened from All files does.
- **The file bar above the image chooses Side by side, Before, After or Difference, and it starts side by side.** The file bar has the image's path, and the button that copies it, as a diff's does. The choice holds in every workspace until the app quits, but a file opened while Before is chosen starts at After. An image the branch adds or removes has nothing to choose, since it has one side. Both sides are drawn in a box as wide as the wider side and as tall as the taller, from its top left, so a pixel is in the same place in each.

  **A changed image, side by side.**

  ![A changed image side by side](../screens/image-side-by-side.png)

- **A strip under the file bar says what kind of image each side is, how many pixels it has and how big a file it is.** Side by side, what it says of each side is over its column. A file the branch adds or removes is named Added or Removed. In Difference, both sides are on one line, which leaves out what kind of image they are when it's the same.
- **Before and After show one side at a time, so flipping between them makes what changed jump out.** Clicking the image or pressing Space flips it.
- **Difference shows After faded to grey, with each pixel that changed tinted yellow and each place that changed outlined.** So a change of a pixel or two can still be seen when a big screenshot is drawn small. The strip says how many pixels changed and in how many places, such as `3,775 pixels in 7 places`. Only what both images cover is compared.

  **What changed in it, with the badge that moved outlined.**

  ![What changed in a changed image](../screens/image-difference.png)

- **A changed SVG drawing is compared as a changed image is, and Source, at the end of its file bar, shows its lines.** So you see what an agent changed in a diagram as it's drawn, and can still read and comment on its lines. A drawing the branch adds or removes has only Source on its file bar. A side that can't be drawn says so. A drawing git holds as binary, such as one in Git LFS, has no lines, and so no Source.

  **A changed SVG drawing, side by side.**

  ![A changed SVG drawing side by side](../screens/drawing-side-by-side.png)

- **Choosing Source or Preview for a drawing here also chooses it for a file opened from All files, and the other way round.** Preview comes after the diff's views, at the end of the file bar, and shows the drawing's pictures again. `files.md` says what the two show for a file opened from All files.
