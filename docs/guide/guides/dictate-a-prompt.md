# Dictate a prompt

Dictate a new or queued prompt, an answer to an agent’s question, a proposal answer or note, or a comment on a file or its diff. A model on your computer hears what you say, so it never leaves it, and the text waits for you to send. The sound isn't kept, unless you turn on **Keep recordings** in [Settings](../reference/settings.md).

## Turn it on

Dictation needs a model, downloaded once, of 0.6 GB on a Mac and 0.7 GB on Windows and Linux, so it asks first. A Mac needs macOS 15 or later. Where dictation can't run, such as on an older Mac, the composer has no microphone, and Settings says why under Dictation. Until you choose, the composer has a microphone beside Send, and the new-workspace dialog has one beside Create, and clicking it offers to turn dictation on. **Turn on** downloads the model, and **Hide the microphone** turns dictation off. You can choose either in Settings too, under Voice, where Dictation is Ask first, On or Off.

![The microphone offering to turn dictation on](../../spec/screens/dictation-offer.png)

Once it's on, the model downloads, and then it's prepared, which can take a few minutes the first time. Until it's ready, the microphone is dimmed, and clicking it says how it's going, as Settings does under Dictation. If something goes wrong, it says what, with Retry, which goes on from what's already downloaded.

![Settings saying how much of the model is downloaded](../../spec/screens/settings-dictation-downloading.png)

Turning dictation off stops a download, and keeps what's downloaded for next time. **Delete the model**, under Dictation in Settings, frees its room, and turns dictation off first if it's on.

## Dictate

| Key | What it does |
|---|---|
| Space, held | Dictates while it's held, and stops when you let go. A tap types a space, as always. Dictating starts at half a second, with what you've said from a moment after you pressed it, so you can start talking straight away |
| `Option-Space`, held | Dictates while it's held, from the moment you press it. `Alt-Space` on Windows and Linux |
| Escape | Stops, and puts the text field back as it was when you started. `Option-Escape` while you still hold `Option-Space`, and `Alt-Escape` on Windows and Linux |

Focus the text field before using these shortcuts. You can also click the microphone beside Send in the composer or beside Create in the new-workspace dialog to start. While speaking, click the square Finish dictation button to keep your words without sending.

![Dictating into the composer](../../spec/screens/dictation.png)

A fine copper line responds quietly along the bottom of the field. It appears once the microphone is listening. It settles during pauses and stays still with Reduce Motion enabled. The normal controls give way to Cancel and Finish dictation until the last words settle. Only your live words appear under the text, with no listening or finishing label.

Finishing releases the microphone while the model works on the last words. Cancelling or leaving the field also releases it, even if the model is still loading or processing speech.

What's heard shows dimmed under what you've typed, as you say it. Each sentence goes in at the cursor, as if you'd typed it, once you've paused at its end and started the next one, and the last when you stop. Sentences said without a pause between them go in together, and pausing in the middle of a sentence leaves it showing until it ends. It can come out a little different from what showed, since the whole sentence is heard again, which gets more of it right. A short phrase said quickly is sometimes heard as nothing the second time, and then it goes in as it was first heard. It also favors names from your project, workspace, branch, changed files, recent chat, and question and proposal options, so project terms, package names and proper nouns come out right when spoken.

Dictation hears 25 European languages, and tells which you're speaking. If you speak one of them, choose it as **Dictation language** in Settings, under Dictation: it's heard better, and never comes out in another alphabet, as a short phrase said quickly can, such as English in Cyrillic.

In the chat composer, release the key to review your words before sending. If you press `Enter` while dictating, Roundhouse finishes the last words and sends the prompt.

The first time, a Mac asks whether Roundhouse may use the microphone. Allow it, and press again. If you didn't, a message says where in System Settings to allow it. Windows doesn't ask: if the microphone is off for apps, a message says to turn on Microphone access and Let desktop apps access your microphone, in Settings › Privacy & security › Microphone.

On a Mac, once holding Space has dictated something the first time, it asks whether Roundhouse may monitor input, which it lists under Input Monitoring in System Settings. With it, dictating goes on while you hold Space even if something else comes in front for a moment. Dictating works without it.

## Dictate a new workspace, answer, note or comment

The new-workspace prompt uses the same shortcuts. `Enter` finishes the last words before creating the workspace. Create returns when dictation ends. Letting go only puts them into the prompt. Escape cancels dictation first, leaving the dialog open.

While editing a [queued prompt](steer-or-queue.md#queue), hold Space or `Option-Space` to dictate. `Enter` waits for the last words and saves the edit. Escape cancels dictation and leaves the editor open. Press Escape again to discard the edit.

In a chat card, focus the answer or note and hold Space or `Option-Space`. Release to review your words. `Enter` starts a new line. `Cmd-Enter` sends the answer. Your draft in the composer stays separate.

When a question takes the composer’s place, use the keyboard to dictate. Focus **Other**, a written answer or the feedback field on a tool request, then hold Space or `Option-Space`. Final text selects your written answer and saves it just as typing does. With multiple choices, your selected options stay selected too. `Enter` finishes the live words and keeps its usual behavior of continuing to the next question or sending the answers. Secret inputs and questions that offer only choices do not support dictation.

![Dictating an answer with the keyboard](../../spec/screens/question-dictation.png)

In a proposal, focus **Write your own answer** under a question or the note at the bottom of the tab. Hold Space or `Option-Space` to dictate. In a written answer, `Enter` starts a new line. The recording controls stay at the bottom of the tab even when you scroll away from the question. Click **Send** or press `Enter` in the note to finish the last words and send your answers and note together. You can send the note by itself.

![Dictating a note on an answer to a proposal](../../spec/screens/proposal-dictation.png)

Focus a comment on a file or its diff and use the same shortcuts. Finish dictation keeps the text in the box; `Enter` finishes the last words and saves the comment. Cancel dictation restores what you had before recording and leaves the comment open.

## Dictate on an iPhone or iPad

In a chat, the microphone is at the end of the row under the prompt. The phone has its own model, which hears you on it, so nothing you say leaves it, and only the composer has a microphone: answers, notes and comments use the keyboard's own dictation.

Until you choose, tapping the microphone offers to turn dictation on, with **Turn on** and **Hide the microphone**, as on a computer. You can choose in the phone's Settings too, from the gear in the workspaces list, where Dictation is Ask first, On or Off, with its language and **Delete the model**. On mobile data, turning it on asks whether to download the model now, or wait for Wi-Fi. The download stops while Roundhouse isn't open, and goes on from there when you're back, so keep it open until it's done. On an iPhone or iPad without enough memory for the model, there's no microphone.

To choose a microphone, touch and hold the mic in the composer or open **Settings › Voice › Microphone**. **System default** lets iOS choose. If a microphone you picked isn't connected, dictation uses the one iOS chooses, and yours again once it's back. If it disconnects while you're dictating, dictation carries on with the microphone iOS moves to.

Tap the microphone and talk. What's heard shows under what you've typed, and Cancel and Finish dictation take the place of the row under the prompt. The arrow sends once the last of what you said has gone in. Leaving Roundhouse finishes dictation, so what you said is in the composer when you come back. The first time, iOS asks whether Roundhouse may use the microphone. If you didn't allow it, a message says so, with **Open Settings**, where you can.

![Dictating into a chat's composer on an iPhone](../../spec/screens/phone/dictation.png)

To help diagnose missed words, turn on **Settings › Voice › Keep recordings** before dictating. It’s off by default. While it’s on, the app saves the audio even if you tap Cancel or no words appear. It also saves the transcript, what you send from that composer and the hints used to recognize words. Those hints can come from typed text, file names and chat history, which the app saves too.

The [recordings](../reference/where-data-is-kept.md) stay on this device, outside iCloud backups. Settings shows how much space they take. Turning **Keep recordings** off leaves earlier recordings in place. To remove them all, tap **Delete recordings** and confirm.

## Mute or pause what's playing

On a Mac or Windows, turn on **Mute sound while dictating**, under Voice in Settings, and the computer's sound is muted while you dictate, so music or a video doesn't drown you out. It's unmuted once you stop, before the last of what you said goes in. Held Space mutes only once it starts dictating, at half a second, so a press you let go of sooner doesn't cut what's playing. Sound you'd muted already stays muted. On a Mac, outputs whose volume it can't set, such as many displays' speakers and some USB speakers and amps, play on. If Roundhouse crashes while you dictate, the sound stays muted, so unmute it with your keyboard's mute key.

On a Mac or Windows, turn on **Pause media while dictating**, beside it, to pause music or video while you dictate. Roundhouse pauses only the app your keyboard's play key controls, which a Mac shows as Now Playing, and Windows in its media controls. It resumes playback after you stop. If you've played it again yourself, or something else has started playing in its place, it's left as it is.

On an iPhone or iPad, **Pause media while dictating** is off by default, and what's playing goes on through the speaker or your headphones. Turn it on under **Settings › Voice** to have iOS interrupt playback while you dictate. iOS fades it out first, so the line appears about a second after you tap. The app playing the media decides whether to resume.

Using a Bluetooth headset's microphone can lower the sound quality. On a Mac, Roundhouse waits briefly for the headphones to switch back to music quality before resuming playback. Start dictating again during that wait and the music stays paused.

On a Mac, pausing uses a part of macOS that Apple doesn't publish. A macOS update could stop it working, and then nothing is paused.

## Dictate in other apps

On a Mac, turn on **Dictate in other apps**, under Voice in [Settings](../reference/settings.md), and you can dictate into any app's text field, such as Slack's, a browser's or Notes'. Click into the field, hold the right Command key, say what to write, and let go. What you said goes in where you're typing, all at once, when you let go. The same model hears it, so it never leaves your Mac, and Mute sound and Pause media work as they do in Roundhouse. It works while Roundhouse is running, whether or not its window is open. In Roundhouse's own fields, Space and `Option-Space` dictate as before, and the right Command key does nothing more.

| Key | What it does |
|---|---|
| Right `Cmd`, held alone | Hears what you say from the moment you press it, and puts it in when you let go |
| Any other key, with it held | Makes it a shortcut, such as right `Cmd-C`, so nothing goes in. Escape does the same |

While you hold it, a strip floats just under the field, showing the words as they're heard, without taking you out of the app you're in. Where Roundhouse can't tell where the field is, the strip floats near the bottom of the screen.

A press you let go of quickly, or one that turns out to be a shortcut, mutes and pauses nothing, and keeps nothing. Password fields are left alone. No words from your projects are favoured there, since it doesn't know which project you're writing about.

It needs Dictation on, and two permissions: **Control other apps**, to put the text in, and **Input Monitoring**, to hear the key in other apps. Until both are allowed, Settings says which is missing and where to allow it, with a button that opens System Settings. macOS doesn't ask about controlling other apps, so you [add Roundhouse yourself](../reference/settings.md#permissions).

Roundhouse puts the text in through Accessibility where the app lets it. Where it doesn't, as in many browsers and Electron apps, it pastes it instead, and puts back what you'd copied a second later, unless you've copied something else meanwhile. Dictate again within that second, and what you'd copied still comes back. What it pastes stays on this Mac, rather than going to your other devices, and clipboard managers that follow the common convention don't keep it.

With **Keep recordings** on, what you dictate in another app is kept too, with the app's name and what went in.

## When it stops by itself

- **Going to another app** stops it as letting go does, so what you said goes in. While you're holding Space, and Roundhouse may monitor input, it goes on until you let go, even in the other app, so the Mac showing something in front for a moment, such as while it checks an app that's opening, doesn't cut you off.
- **The composer going,** such as for Settings, another chat, the file tab, a tool request that replaces the composer, the workspace being archived or the app losing its hub, stops it, and drops what was still showing. A hub restarting, such as to finish an update, leaves the composer where it is, so you can go on dictating.
- **Leaving an answer or the proposal tab, hiding a comment or closing the new-workspace dialog** drops tentative words and keeps finalized text. Starting dictation in another field ends the old recording too.
- **Losing the microphone,** as when a call or Siri takes it on an iPhone, or it's unplugged from a computer, stops it. What you'd said into one of Roundhouse's fields goes in, a message says why it stopped, and nothing is sent.
- **Recognition falling too far behind** stops the microphone. Once the model responds, a message says it couldn't keep up; text already finalized stays in the field. Try dictating again.
