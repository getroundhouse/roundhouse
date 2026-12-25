# Prompts and the queue

How a prompt is sent, what it can carry, and what happens to one sent while the agent works.

## Sending

| Key | With the agent idle | While the agent works |
|---|---|---|
| `Enter` | Sends | Steers: the agent reads it at its next chance |
| `Cmd-Enter` | Sends | Queues it for when the agent finishes |
| `Cmd-.` | | Stops the turn |

A chat's prompts reach the hub in the order you sent them, even when one is still adding a large file, so the agent never reads them out of order.

To copy a prompt's text, hover over its row in the chat and click the copy button overlapping the bubble's lower right corner. It stays clear of the reply below, adds no spacing, and doesn't move the conversation when it appears. A prompt with only files has no copy button.

## Files

A prompt can carry files, and one with files needs no text.

Images and filenames appear above your text. Use the × to remove a file before sending.

- **On desktop**, paste an image, drop files on the composer or choose `Attach files…` from the `+` menu.
- **On iPhone or iPad**, tap `+` to [take a photo or choose photos from your library](../../guides/send-photos-on-iphone.md). To paste one or more copied photos, tap the photo suggestion above the keyboard. You can also touch and hold the message field and tap **Paste**.
- **Any kind of file can go,** up to 100 MB, and at most 10 with a prompt.
- **Each file is saved in the workspace's `.context/attachments/`,** and the agent is told where, so it can open it then or later. Git is told to ignore that folder.
- **Images go in the prompt itself too,** up to 32 MB between them, and so does a text file up to 32 KB, so the agent sees them without opening anything.

![A prompt that carried a screenshot and a log, and two more files waiting in the composer](../../../spec/screens/attachments.png)

In the chat, a prompt's images show small above its text. Click one to [zoom in and move it](what-a-chat-shows.md#an-opened-image).

Other files appear below the images. On desktop, rest the pointer on a file chip to see its full name and size. Click a sent text file to open it in the [file tab](../the-diff.md#a-file-opened-from-all-files). You see the workspace copy, including any changes since you sent it.

The hub keeps each image, so it's still there after the workspace is archived. Other files are only in the worktree, so archiving takes them with it.

## What's typed is kept

What's typed and attached in a composer is kept by the hub until it's sent:

- It's there when the app opens again, however it stopped.
- Typing is saved every half second.
- A prompt that can't be sent comes back to its composer, files and all.
- Closing the chat lets go of it.

## Steering

Steering keeps the current agent, model and speed. Claude Code can change effort once it has read earlier prompts. Other agents keep the current effort. If the agent can’t apply your choice, your draft comes back and you can queue it instead.

A prompt sent with `Enter` while the agent works is read at the agent's next chance, such as when a running tool finishes.

- **Until it's read, it shows faint,** at the end of the chat, above the working line.
- **Once it's read, it's where the agent read it,** after what the agent did before then.
- **One sent while the agent writes its last reply** starts a new turn straight after.
- **One the agent can't read during its turn,** as Codex can't during a review, it reads once the turn ends, with any you sent after it.

## The queue

`Cmd-Enter` queues what's typed for after the agent finishes.

- **Each queued prompt is its own turn,** sent in order once the agent has nothing left to do.
- **Each prompt keeps its original agent, model, effort and requested speed.** If the hub can't use that choice, the queue holds. You can take the prompt out and queue another with a different choice.
- **The queue sits above the composer.** On desktop, the model appears only when the prompt’s settings differ from the composer’s. A paperclip marks a prompt with files.
- **A prompt's buttons show while the pointer is over it:** change it, take it out, or send it now.
- **Edit a prompt in place.** On desktop, images and filenames appear above the text. You can change only the text. **Save** or `Enter` keeps your edits. **Cancel** or Escape restores the original. Your draft in the composer stays as it was.
- **The arrow sends the prompt now.** During a turn the same steering rules apply. If the agent can’t use that choice, the prompt stays in the queue.
- **The hub owns the queue,** so it's sent with the app closed, and every client shows the same one.
- **A compaction waits here too,** typed as `/compact` or from `Compact` on the context's card, as `Compact` and what to keep, and the agent compacts when its turn comes. It can be changed or taken out like a prompt. Its arrow can't steer the agent, since the agent compacts only between turns.
- **Your reply to a proposal waits here too** while the queue is held. It says `Answered` if you chose an option or wrote an answer, or `Replied` if you sent just a note. You can send it now. To change it, take it out of the queue. That takes your reply back and lets you answer the proposal again.

An agent can steer or queue a prompt in another chat on the same hub. Its prompt uses the receiving chat’s current agent, model and effort, even if you’ve picked something else for your next prompt. Click the chat name beside `Message` to open the receiving chat, or the name beside `From` to go back to the sender. The prompt waits if the receiving agent needs approval.

You and agents in other chats on the hub can edit, remove or send any queued prompt that you or an agent wrote. The chat shows whoever last changed the text as the sender.

## Stopping

`Cmd-.` and the Stop button stop the agent's turn. The agent itself stays, and takes the next prompt.

- **A steered prompt the agent hasn't read is dropped,** and says so in the chat. So is one still waiting, for setup to end or for the agent's machine to be reached.
- **The queue holds,** and says it's waiting. It also holds when the agent goes away mid-turn, or its turn fails, as on a usage limit, or the hub can't give it the prompt that would start a turn.
- **Sending any prompt lets the queue go on,** once that turn ends. So does the arrow on a queued prompt, which sends it as a new turn.

The hold lasts through a restart of the hub.

If the hub can't reach the agent's machine when you stop, Stop answers at once and holds the queue, and the agent's turn is stopped as soon as the machine can be reached. The same goes for an approval you answer meanwhile: it's recorded, and the agent gets it then. A restart of the hub in between, an update's or a crash, loses neither the prompts you sent nor your answer: the agent gets each once, and the queue goes on. What it loses is a Stop that was waiting for the machine, though the queue stays held, so stop again if the turn goes on. An answer with a secret typed in it can't be kept, so the question is asked again. A machine still running an older version of Roundhouse can't keep anything for when it's reached, so a prompt sent to it meanwhile is dropped, and an approval isn't taken until it can be reached.

Stopping a turn doesn't reach work the agent left in the background, such as a server it started.
