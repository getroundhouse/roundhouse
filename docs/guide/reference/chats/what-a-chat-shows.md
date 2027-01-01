# What a chat shows

A chat shows your prompts, what the agent wrote, and everything it did on the way. Open a tool call to see its details.

Rest the pointer on a prompt for a button at its left that copies what it says.

## When one chat stops updating

On desktop, if the hub is connected but a chat stops updating, Roundhouse tries to load it again. If that fails, open the warning triangle on the chat’s tab and choose **Retry**. If no messages have loaded yet, choose **Retry** in the empty chat.

Retry reads the same chat again. It keeps your draft and files and never resends a prompt.

## While the agent works

- **The working line ends the chat:** the mark with its light sweeping, and how long the turn has taken so far.
- **A thought still being written** is a muted line above it.
- **A prompt you've sent that the agent hasn't read** shows faint, above the working line.

![The agent partway through writing a reply](../../../spec/screens/streaming.png)

## Steps

When an agent reports a step checklist for its task, it sits in a collapsible tray directly above the composer (above any queued prompts) instead of repeating snapshots in the transcript.

- **Collapsed by default** to the step currently in progress and a progress count, such as `2 / 4`.
- **Click the tray to open every step** in order — done, in progress, pending, or skipped — along with any brief note from the agent. Long lists scroll inside the tray without crowding the chat.
- **Once every step is done or skipped,** the tray collapses to a quiet summary until you send the next prompt.

![The steps tray expanded above the composer](../../../spec/screens/steps-expanded.png)

## A finished turn

A finished turn ends with how long it took and when, such as `1m, 48s · 2:15 PM`, and a button that copies the agent's final message.

On a Mac, the speaker before Copy reads that message aloud, on your Mac, with Markdown's marks taken out. While it reads, it's a Stop button, and pressing it again stops. Pressing another turn's speaker reads that one instead. It reads with speech's voice, so the first time, a card asks to turn speech on, which downloads the voice, about 65 MB, and reads the message once it's ready. With speech Off in [Settings](../settings.md), there's no speaker, and a chat in [conversation mode](../../guides/talk-with-the-agent.md) has none, since its replies are read out already.

Rest the pointer on the time, or tap it on a phone, to open the turn's card. The card shows which models answered, when the turn started and ended, and how long it took. If you changed models after approving a plan, **First used** and **Also used** name the two models.

When the agent reports token counts, the card adds up its requests for that turn, leaving out subagents. **Input** counts fresh input. **Cache read** and **Cache write** count input read from or written to the cache. **Output** includes thinking.

Codex gives a zero for cache writes when the model leaves that count out. It doesn't say when the cache expires, so there's no countdown.

![A finished turn's card](../../../spec/screens/turn-card.png)

### When Codex reroutes a request

A line in the chat marks where Codex reported the change. On the card, **Rerouted to** names the model that answered that request. **Reported** says how far into the turn the report arrived. If the original model hadn't answered yet, the card labels it **Requested**.

Codex reports only the first reroute in each of its turns, so a different model may have finished the work. Planning and carrying out an approved plan can each have a report on the same card.

![A change of model in the chat](../../../spec/screens/model-rerouted.png)

![The turn card names both models and shows when Codex reported the change](../../../spec/screens/turn-card-rerouted.png)

## Selecting text

- **Right-click what's selected and choose Copy,** or press `Cmd-C`.
- **With nothing selected, right-click a reply and choose Copy reply.** It copies that part as the agent wrote it, with its Markdown. What the agent wrote after a tool call is a separate part.
- **Right-click a link for Open link and Copy link.** A site's chip in a tool call has the same two.
- **Shift with an arrow key makes what's selected longer or shorter at the end you moved last,** a character at a time, or a line with up and down. With Option, or Ctrl on Windows and Linux, it goes a word at a time. The chat scrolls to bring that end into view, so held down, it goes on past the window's edge. The keys do the same in a proposal's page and in a Markdown file shown rendered.

## Tool calls

An icon and a verb show what the agent did. A short line in the margin marks a proposal reply or an update from another chat. It stays faint until the agent reads it.

**Click a chip to open what it names.** Click elsewhere on a call to show or hide its details. A chevron appears under the pointer when there’s more to see.

On desktop, click the filename beside `Read 1 image` to open the current file. Click `Read 1 image` to see the image the agent saw, even if the file has changed. Click that image to enlarge it. A filename with line numbers opens at the first line shown on the chip.

Three or more calls to the same tool in a row can share one line with a count. Open the group to [inspect the calls](../../guides/inspect-repeated-calls.md). Calls with individual descriptions, failed calls and denied calls stay separate.

| Call | Its line says | Opened, it shows |
|---|---|---|
| A command | What the agent said it's doing, and the command | The command, then what it printed |
| Reading a file | The file, and how much was read, such as `Read 10 lines` | The lines, numbered and highlighted |
| An edit | The file, and lines added and removed, such as `+5 −2` | Its diff |
| A patch of several files, as Codex makes | How many files, such as `Edit 2 files`, the lines added and removed, and the files' names | Each file's path, then its diff |
| A search | Its pattern, where it looked, and how much it found | The matching lines, under their files |
| A web search | What it looked for, and how many pages it found, where its agent says which | The pages, which open in the browser, then what was made of them |
| A fetch | The site, which opens the page in your browser | The address, what was asked of it, and the answer |
| Making an image, as Codex can | What it was asked for, once it's made | All of what it was asked for, then the image |
| A call of [the browser](../../concepts/the-browser.md) | What it did, such as `Clicked Next page on shop.example`, once it's done | Its input, then what came back, and a screenshot it took |
| Any other tool | Its name made readable, and the MCP server it's from, by the name you gave it if it's one of Roundhouse's | Its input, then what came back |

![Commands, one opened with its output](../../../spec/screens/tool-commands.png)

- **A call that failed says so on a red line under it,** such as `Exit 1`, or `Timed out` or `Stopped` for a command that didn't exit, where its agent says, with the first line of what went wrong. It shows while the call is closed, so a failure is never hidden.
- **A command that returned early** says `Went on in the background` under what it printed by then. Codex sends the result when the command finishes, even if the turn has ended.
- **A command that only reads a file shows as reading it,** with the file's name, and opens to what it printed. That's a command that runs one program to print a file, such as `cat a.rs` or `sed -n '1,40p' a.rs`, so `cd src && cat a.rs` shows as a command. One that only searches shows as a search, and opens to its matching lines under their files, or to what it printed. A patch of one file shows as an edit or a write of it does, and a look at an image shows as reading it, opening to the image.
- **A web search whose agent says what it found only in words doesn't say how many pages it found,** and opens to the words. One whose agent completed without sharing its results says `Results not available` on its line and doesn't open.
- **An MCP tool can return both text and structured data.** If both contain the same JSON, **Output** shows it once, formatted for reading. Choose **Show original** to see the text as the tool sent it, then **Show formatted** to switch back. If the two differ, you can collapse **Structured data** under the text.
- **A browser call says what it did by the names of what it acted on and the page's site,** such as `Typed usb c cable into Search on shop.example`, and never repeats what was typed into a password field. One that failed says what it couldn't do, with why on the red line. Until it's done, and for every call in an Antigravity chat, the line says what the agent asked for, such as `Click` or `Type into a field`, without what it typed. Opened, a call shows its input, what was typed included. An Antigravity chat shows no screenshot for a browser call.

![Browser calls, each saying what it did, and one that failed saying why](../../../spec/screens/tool-browser.png)

- **Hover over an edit or its filename** to [preview that step](../../guides/inspect-an-edit.md). Scroll in the preview to see the rest. Click the filename to see the workspace diff or click the row to keep the edit open and copy added lines.
- **You can select text in an opened call,** such as a URL in a tool's JSON input, a command and what it printed, what went wrong, or a question and its answer. Dragging from one reply into the next includes the calls open between them. `Cmd-A` includes every open call.
  Selection skips a search's matching lines, a web search's pages, what a fetch asked, what you told the agent when you denied a call, and output over 16 KB.
- **A command has a button that copies all of it,** to run elsewhere.
- **An image a call sent back, such as one it read, opens with a click,** as big as it is, up to what fits in the window, and [zooms and moves](#an-opened-image) there. Escape or a click closes it.

![File calls, an edit opened to its diff](../../../spec/screens/tool-files.png)

## Thinking

What the agent thought is a line like a call's, saying `Thinking`, with the start of the thought. Click it to read the whole thought.

Turn on `Always expand thinking` in [Settings](../settings.md) to see thinking in full as it arrives.

Codex highlights stay on one line even with that setting on. If the text is cut off or the summary has more lines, click the highlight to read it in full. If you open it while Codex is still writing, it stays open when Codex finishes. Some thoughts have no summary.

## Subagents

An agent can hand part of its work to a subagent. Its call says what the subagent is for, its kind, the model it runs on, and how many calls it's made, such as `Haiku 5.5 · 3 calls`.

- **Opened, the call shows what the subagent was asked,** what it's done lately while it works, and its report once it's done.
- **Click the subagent’s chip to open its tab** and see everything it did in order. If the call has no chip, use `Open` at the end of the line.
- **A call that sends a subagent a message, waits for it or stops it names it,** as `Message`, `Wait for` or `Stop` and what the subagent is for. If a call names several subagents, each chip opens its own work. Open the message itself to see what it asked.
- **The band at the top of the tab says where the subagent stands,** such as `Working · Opus 5.6 · 3 calls · 24k context`. Its context is how many tokens its conversation holds, not what it has used in all, so it can fall when the subagent compacts.
- **A workspace has one subagent tab.** Opening another subagent shows that one in the same tab. `Cmd-W` closes it.

![Two subagents' calls, opened](../../../spec/screens/tool-subagent.png)

A subagent's work is kept out of the chat, so it doesn't bury the conversation it's part of. A subagent that starts working again after it finished, as Claude's does when the agent sends it a message, and Codex's does with follow-up work, says so in the same call, its time counts from when it started again, and its report is the one it gives next. Codex names its subagents by their task paths, and a message to one doesn't by itself start more of its work. What it was asked appears only when Codex supplies it.

Roundhouse turns off Codex’s built-in subagents for chats using a [connected ChatGPT plan](../../guides/connect-codex.md). It also turns off Antigravity’s built-in subagents and Dynamic Workflows. You can still ask either agent to [start another chat or workspace](../../concepts/orchestration.md).

## Proposals

An agent can write a proposal for a bigger decision, such as which design to build. It explains what’s at stake and gives you questions with options, tradeoffs and a recommendation. Look for `Proposed` and the title in the chat.

- **Click the proposal title to open its tab.** The first time, the tab appears beside the chats without taking you away from what you’re doing.
- **The tab has an outline of the proposal on the left.** Click a part to go to it.
- **Each option is a card,** with its letter, its title, and `Recommended` on the one the agent recommends.
- **The images and videos the agent points to show on the page,** such as a diagram, a screenshot or a recording in the workspace, as they were when it proposed, and so do the diagrams it writes in Mermaid. A video plays where it is if it's a WebM, as one in a reply does. A click on an image opens it, where it [zooms and moves](#an-opened-image).
- **The agent can go on working, or stop, while you read it.** Ask it about the options in the chat meanwhile.
- **Your reply doesn’t wait for the queue.** If it never reaches the agent, you can reply again. The agent can still read the missed reply, but the proposal stays open until you answer again.
- **A workspace has one proposal tab.** Opening another proposal shows that one in the same tab. `Cmd-W` closes it.

![A proposal in the proposal tab](../../../spec/screens/proposal-tab.png)

The agent can revise a proposal before or after you reply.

- **The tab shows the newest revision,** with what changed since the one before at the top. Options the agent kept keep their letters, so dropping B leaves C as C.
- **The call that revised it has its own line,** `Revised`, and each line says which revision it wrote, how you replied or which revision replaced it.
- **If it's revised while you're reading it, or part way through answering,** the tab stays as it is, with what you'd chosen and written, and a banner says the newer revision is there. Nothing can be sent until you click `Show revision 2` or the proposal title in the chat. Your note comes with you. Check your answers again, since a change to a question or its options can clear an answer.

![A revised proposal in the proposal tab](../../../spec/screens/proposal-revised.png)

For each question, **choose an option, write your own answer or leave it undecided.** Click `Chosen` to clear a selection. If you switch to an option, the words you typed stay in the field. Click back into the field to use them instead.

Use the note at the bottom for anything about the proposal as a whole. On desktop you can [dictate both answers and notes](../../guides/dictate-a-prompt.md).

**Click `Send` or press `Enter` in the note** to send your answers and note together. You can send just a note. Questions you leave blank stay undecided, even when the agent recommends an option.

- **The tab shows what you sent.** The agent sees each answer with its question and the note separately. If it's working, it reads your reply at its next chance. If you stop the agent before it reads your reply, the line says so. You can ask it to read the reply on the proposal.
- **The chat says `You answered`** if you chose an option or wrote an answer, or `You replied to` if you sent just a note. A chat’s title never comes from a proposal reply.
- **If another agent replies,** its chat’s name comes first. Click the name to go there. In either chat, click the proposal title to see the proposal and the reply.
- **Each revision takes one reply,** from you or another agent. To change an answer or decide something later, tell the agent in chat or ask it to revise the proposal. The next revision opens in the same tab.
- **Closing the tab sends nothing.** You lose unsent choices and writing if you close the tab, open another proposal in it or quit the app. A new proposal from the agent waits while you have an unsent reply.

![Choosing an option in the proposal tab](../../../spec/screens/proposal-choosing.png)

![An answered proposal in the chat](../../../spec/screens/proposal-answered.png)

The agent withdraws a proposal it won't use, such as when you decide another way in the chat, and says why. The call has its own line, `Withdrew`, with why, the proposal's line says `withdrawn`, and its tab says why at the top, with nothing to choose.

![A withdrawn proposal in the chat](../../../spec/screens/proposal-withdrawn-line.png)

## When an agent starts a workspace

The chat that handed off the work shows `Following` while Roundhouse creates the workspace, runs setup, starts a chat and sends the prompt. Click the workspace name to open it as soon as it’s ready. In Claude Code, the `Started` line also shows the workspace and the start of the prompt. Open the line to read the whole call.

- **Prompt sent** means the new agent has the prompt. It may still be working. If setup failed, the same line says so. Click the chat name to see how the work is going. In that chat, click the name after `From` to go back.
- **Prompt not sent** says why the prompt didn’t reach the agent. Click the chat name to open it, even if it’s been closed. If there’s no chat, the line names the workspace. A broken link means Roundhouse couldn’t create it.
- **Stop** tells the agent that started the workspace you’ve stopped following its progress. The workspace keeps starting and its agent can still get the prompt.

## When an agent starts a chat

An agent can start a chat in any ready workspace on the same hub. Chats in the same workspace share files and a branch, so Codex can review Claude’s changes before they’re committed. In Claude Code, click the chat name on the `Started` line to open it.

## Work in the background

When Codex moves on to other work, a command still running appears at the bottom of the chat once it’s run for 1.5 seconds. Shorter commands and their results still appear in the conversation.

A turn can end with a command, a subagent, a call to an MCP server's tool or a monitor still running. The chat shows up to four items on separate lines, counting tasks, pull request follows and workspace starts together. A follow of a whole stack counts once. A call to an MCP server's tool says the server, by the name you gave it if it's one of Roundhouse's, and the tool, such as `GitHub (Northwind): Create issue`.

![A turn that ended with the test suite running in the background](../../../spec/screens/background.png)

Click **Stop** on a follow to end just that follow. Roundhouse tells the agent what you stopped following. If the agent was idle, the news can start a turn.

With more than four items, each kind with several gets one line, such as `6 subagents` or `9 follows`. A single item keeps its own line. Click a count to show the items under it in their original order. Click it again to close the group.

![Thirteen tasks in the background, the subagents' line opened](../../../spec/screens/background-many-open.png)

- **A command the agent didn't describe** shows `Run` and the first line of the command.
- **What a subagent has in the background** is at the end of its subagent tab, rather than in the chat. Once the subagent ends, what it left going moves to the chat.
- **The mark shows something is running:** a slower light on its inner row, or the light still sweeping the whole fan while a subagent is going.
- **A group of follows** shows the PRs with failed checks first. Click a count such as `+3` to see all the follows, what each waits for and its progress. Each PR's chip, on the line and on the follow's news, works as [one in a reply](#issues-and-pull-requests-in-a-reply) does: a click opens it, and resting the pointer on it shows its card. A stack follow includes open PRs lower in the stack, and several follows can run together.
- **When the agent picks up again by itself,** the chat says how each task ended and when, before what the agent did about it. A turn started by what a monitor watches for happening has no line, since nothing says why until the turn is over.
- **A Codex command finishing doesn't start another turn.** Its line leaves the list and the chat keeps the output and exit code. Ask Codex to check the result if you want it to carry on.
- **Closing the chat asks first,** while something is running.

![The agent picking up by itself, after a subagent finished and after a wait ended](../../../spec/screens/picked-up-by-itself.png)

## Code blocks

Rest the pointer on a code block for a button at its top right that copies its code. Code blocks in your prompts and in the agent's thinking have one too.

Code in a block that names its language is coloured for it, in the same colours as the diff.

## Images in a reply

When an agent embeds an image or SVG in a reply, the hub keeps a copy as it was when the reply came. You can still see it after the original changes or disappears, even after you archive the workspace.

An agent can embed an image outside the worktree by giving its full path on the workspace's machine. That can put a private image in chat history before you open the chat. Roundhouse doesn't fetch images from the web.

Each image can be up to 32 MiB on disk and 256 MiB once decoded. The worker checks every linked image in a reply, including those in the worktree. It skips images over 32,768 pixels on either side or 67,108,864 pixels overall.

The worker has 10 seconds to save up to 128 MiB of linked images and videos in one event. It counts a repeated address once. If time runs out, the text arrives without any of that event's linked images or videos. The reply shows the filename and reason for each one the worker couldn't keep.

![A saved setting and the reason the full screenshot couldn't be saved](../../../spec/screens/reply-image-skipped.png)

A diagram the agent writes in Mermaid, in a code block whose language is `mermaid`, shows in the reply as a picture, once the reply has it all. One the app can't draw shows as its code, with a red line under it that says why, such as where the mistake in it is.

The app draws bar and line charts, flowcharts, sequence diagrams and most other kinds Mermaid has.

![A reply that draws a diagram](../../../spec/screens/reply-diagram.png)

![A reply whose diagram has a mistake in it](../../../spec/screens/reply-diagram-not-drawn.png)

![A reply that points to a screenshot in the workspace](../../../spec/screens/reply-image.png)

- **A click opens it,** as big as it is, up to what fits in the window, whether it's alone on a line or among the reply's words. Escape or a click closes it.
- **A right-click opens its menu,** in the reply and once it's opened. **Copy image** copies a PNG, whatever kind of image it is. Linux doesn't have it. **Save image as…** saves the file the agent sent. **Open file** shows the file as it is now, and **Copy path** copies where it is in the worktree.
- **A diagram's menu also has Copy Mermaid,** which copies what the agent wrote. A diagram is saved as a PNG.
- **An image in your prompt, or from a tool,** can be copied and saved the same way. One attached to a draft can be removed from its menu too.
- **A large image**, such as a design's board, is drawn smaller in the reply, and opens at all of its pixels.
- **An image in a link goes where the link does** instead, as a badge does.
- **Some images open nothing:** one in a heading, a table or a footnote, one written with its address given elsewhere in the reply, as `![The board][board]` is, several together in bold or italics with no words, one beside nothing but HTML, and one in what a subagent did, shown under its call.

![The board's screenshot, opened](../../../spec/screens/reply-image-opened.png)

### An opened image

An image opened from a chat or a proposal's page zooms and moves, so one far bigger than the window can be read at its own size.

- **Pinch to zoom it,** or turn the wheel with `Cmd` held, which is `Ctrl` on Windows and Linux. It zooms about the pointer.
- **Drag it, or turn the wheel, to move it.**
- **The bar says the zoom, and its switch goes back to Fit, or to 100%,** where each of the image's pixels is on one of the screen's.
- **A click that doesn't drag closes it,** and so does Escape.

[Keys](../keys.md#an-image) has its keys.

## Videos in a reply

A video the agent's reply points to plays in the reply, if it's a WebM in the workspace, such as a recording of a change at work. Roundhouse tells the agent how to make one the app plays. The hub keeps it as it was when the reply came, as it keeps an image.

![A reply that points to a recording in the workspace](../../../spec/screens/reply-video.png)

- **Play starts it where it is,** and the bar under it pauses it, says where it is of how long it is, and goes elsewhere in it with a click along its track.
- **Expand opens it over the window,** as big as fits, playing on from where it is. Escape closes it.
- **It stops when you scroll it out of sight.**
- **Another kind of video, such as an MP4, shows nothing** in a reply. Opened from All files, it opens in your system's player.

## Links to files

On desktop, a link to a file in a reply shows as a file chip. Rest the pointer on it to see its path, or click to open it in the [file tab](../the-diff.md#a-file-opened-from-all-files).

Right-click the chip to add the file to your prompt, find it in All files, copy its path or open it in another app. [A file's menu](../the-diff.md#a-files-menu) has every choice. A file's chip in a tool call has the same menu.

Roundhouse asks agents to link to files by their paths from the top of the worktree. A filename written as plain text stays text.

A full path can open a file outside the worktree, including from a tool call. The file opens [read-only until you choose Edit file](../the-diff.md#editing-a-file). Click the filename to see the current file, or the Read row to see what the agent received.

A link to `src/main.rs:42` highlights line 42. A link to `src/model.rs:23-27` highlights lines 23 through 27. The file opens in source view with the first linked line near the top when there’s room below it.

The caret sits at the start of that line. You can scroll away and back without losing the highlight.

Press Escape to clear the highlight without losing your place. If Find is open, Escape closes it first. Clicking in the code, moving the caret or selecting text also clears the highlight.

A link to a folder in the worktree opens it in All files, at the top of the list, and leaves the file tab as it was. Roundhouse asks agents to end a folder's link with a slash, such as `.context/screenshots/`, so its chip shows a folder's icon. A worktree file opened from a link shows in All files too, with the folders it's in opened.

![A reply with a file chip labelled file guide](../../../spec/screens/reply-file-chip.png)

## Links within Roundhouse

Click a project name to show it in the sidebar. Roundhouse expands the project and leaves your chat open. On iPhone, tap the name to go to the project in the workspace list.

Click a workspace or chat name in a prompt or reply to open it. The mark beside the name changes as the agent works. On desktop, a link to an archived workspace or one of its chats opens its [read-only history](../../guides/search.md#read-an-archived-workspace). The workspace stays archived.

On desktop, right-click the name and choose **Copy link** to paste it somewhere else.

Paste a Roundhouse link to a project, [workspace](../../guides/link-to-a-workspace.md), chat or proposal into a prompt on desktop, iPhone or iPad to see its name. Links also work in **New workspace**, queued prompts, answers to questions, tool feedback, [proposal answers and notes](#proposals) and comments on files and diffs. Secret answers stay masked. If you type the address, a space after it finishes the link. The agent gets the full address.

Click a proposal’s title to open it in its chat. The icon is blue while the proposal waits for you and gray once you’ve answered. A line through the title means the agent withdrew it.

A red broken link means this hub couldn’t find what the link names.

![A reply with links to a chat, a workspace, a project and a proposal](../../../spec/screens/roundhouse-links.png)

## Issues and pull requests in a reply

A link to an issue or a pull request on GitHub in a reply shows as a chip, whatever the link's words: its state's mark in its state's colour, its number, and, the first time the reply links to it, its title. Roundhouse tells the agent to link to each one it mentions, and which repository on GitHub its workspace's is, so its links go to the right place. A number written alone, such as `#1021`, stays as it's written, since it could be another repository's, or the number of something else. A subagent's report, a plan and a proposal show chips too. In a prompt and a thought, a link stays a link.

![A reply's issues and pull requests as chips](../../../spec/screens/references.png)

- **A click opens its link,** to where it goes on GitHub, such as a comment.
- **Resting the pointer on one shows its card:** where it stands, such as where a pull request is in the merge queue, in the bar's words, who opened it and when, its labels, a pull request's lines changed and checks, the workspace it's in, and the start of what it says.
- **A right-click, or the ⋯ on its card, opens its menu:** Open on GitHub, Copy link, and Go to the workspace it's in, unless that's archived.
- **Copying and Find use the link's words as they're written,** such as `#1021`, not the title.
- **A red broken link** means Roundhouse couldn’t find the issue or pull request. Click it to try opening it with your own GitHub account.

The hub looks each up on GitHub with the account the workspace's pull request is read as, for every client at once, and looks again about once a minute while one is on screen, so a pull request that merges says so. A chip of a pull request a workspace's bar shows says what the bar does.

![A pull request's card](../../../spec/screens/reference-card-pull-request.png)
