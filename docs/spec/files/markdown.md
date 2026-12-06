# Markdown files

A Markdown file opened from All files shows rendered in the file tab, as the chat shows Markdown. So a README, or a doc the agent wrote, reads as formatted text, not as its marks.

- **A Markdown file shows rendered, in a column as wide as the chat's, as the chat draws Markdown.** A file is Markdown when its name ends in `.md` or `.markdown`, in capitals or not. Its text selects and copies as a reply's does, with a blank line between its blocks. The switch that shows its source instead is in `files.md`.

  **A Markdown file opened from All files, rendered.**

  ![A Markdown file rendered](../screens/markdown-opened.png)

- **A web link in a rendered file opens in your browser, as one in a reply does.** *Not built:* an image the file points to in the worktree showing in it, and a link to another file in the worktree opening that file in the file tab (#1856). Until then, an image the file points to shows nothing. A link to another file, such as `docs/guide.md`, is passed to the system as it's written, which opens it if it can.
- **A rendered Markdown file scrolls with the keys a chat does.** Up and Down scroll it a line, Page Up and Page Down a screen, and Home and End go to its top and its bottom. `Option-Up` and `Option-Down` step it to the heading before and the one after, with that heading at the top, as they step a chat between its prompts. With Shift, they move the end of what's selected to that heading.
