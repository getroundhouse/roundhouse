# Changed images

A changed file that isn't text shows what it was and what it is, rather than git's line saying they differ. An image is compared as pictures, so you can see what an agent changed in a screenshot or a diagram.

- **A changed image shows as it was in the commit the diff was taken from, as Before, and as it is in the worktree, as After.** An image the branch adds shows only After, and one it removes shows only Before. An image Git LFS keeps shows as itself, rather than as the pointer git holds in its place.
- **Any other file that isn't text says so in place of a diff, and takes no comments.**
- **A bar above the image chooses Side by side, Before, After or Difference, and it starts side by side.** The choice holds in every workspace. Both sides are drawn at one scale from their top left, so a pixel is in the same place in each.

  **A changed image, side by side.**

  ![A changed image side by side](../screens/image-side-by-side.png)

- **A strip under the bar says what kind of image each side is, how many pixels it has and how big a file it is.** Side by side, what it says of each side is over its column. A file the branch adds or removes is named Added or Removed.
- **Before and After show one side at a time, so flipping between them makes what changed jump out.** Clicking the image or pressing Space flips it.
- **Difference shows After faded to grey, with each pixel that changed tinted yellow and each place that changed outlined.** So a change of a pixel or two can still be seen when a big screenshot is drawn small. The strip says how many pixels changed and in how many places, such as `3,775 pixels in 7 places`. Only what both images cover is compared.

  **What changed in it, with the badge that moved outlined.**

  ![What changed in a changed image](../screens/image-difference.png)

- **A changed SVG drawing is compared as a changed image is, and Source, at the end of its bar, shows its lines.** So you see what an agent changed in a diagram as it's drawn, and can still read and comment on its lines. Preview, at the end of the diff's views, shows its pictures again. Source and Preview are one choice with those of a file opened from All files, so choosing either in one place holds in the other.

  **A changed SVG drawing, side by side.**

  ![A changed SVG drawing side by side](../screens/drawing-side-by-side.png)
