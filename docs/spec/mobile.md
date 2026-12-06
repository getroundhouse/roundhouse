# The iPhone app

One hub's workspaces and chats, on a phone or an iPad, for keeping work moving away from the desk. It does less than the desktop app on purpose: it shows what the agents are doing, answers them, and starts new work, and leaves reviewing and merging to the desktop.

## Reaching the hub

- **A phone pairs with one hub, by scanning a QR code with the Camera app.** `roundhouse device pair`, on the hub's computer, shows the code and waits. The code opens the app with a link, and the app pairs without anything to type. The link can be pasted too, for a phone that can't scan. Pairing with another hub replaces the first, so a link opened while paired asks first, since any app can open one. *Unconfirmed.*

  **A phone that has never paired.** *Unconfirmed.*

  ![The pairing screen](screens/phone/pairing.png)

  **A link that isn't a pairing link.** *Unconfirmed.*

  ![Pairing, saying why the link didn't work](screens/phone/pairing-failed.png)

  **A link to another hub, which asks before it replaces the first.** *Unconfirmed.*

  ![Asking before pairing with another hub](screens/phone/pairing-another.png)

- **The phone reaches the hub from anywhere it has the internet,** while the hub's computer is awake, as `hubs.md` says. The hub's QR code holds the hub's key and its relay, or, for a hub that has reached no relay, the addresses it has on its own network, so that a phone on that network still reaches it. The phone dials the hub by its key through the relay, and iroh moves it to a direct path once one forms, so it needs no VPN, and no address of the hub's but that. *Unconfirmed.*

  **A hub the phone can't reach.** *Unconfirmed.*

  ![The app saying it can't reach the hub](screens/phone/unreachable.png)

- **What the phone keeps is enough to connect again and open where it was left, and no more.** The phone's own key is in the Keychain, for this phone only, so no backup carries it to another, and it's the same for every hub. The hub's name, key and relay, and which workspace the app was left on, are in the app's own files, and none is secret. Forgetting the hub, or replacing it, forgets them, but not the key. Removing the phone on the hub, with `roundhouse device revoke`, closes its connections at once and has the hub refuse the phone's key until it pairs again. *Unconfirmed.*
- **A lost connection comes back without asking, unless only a person can bring it back,** by the rule every client follows, in `hubs.md`, and the app says it's trying. A hub that doesn't list the phone's key, or is ahead of this app across a protocol break isn't tried again until the app comes back to the front, and the hub screen says why. Coming back to the app after 20 seconds away connects again at once, since a phone that slept may hold a connection that's gone without a word. What's typed and what's shown stay as they were. *Unconfirmed.*

  **Connecting, before the hub has answered.** *Unconfirmed.*

  ![The app connecting to its hub](screens/phone/connecting.png)

  **A hub older than the app, across a protocol break.** *Unconfirmed.*

  ![The hub screen saying the hub needs updating](screens/phone/hub-older.png)

  **A hub lost while its workspaces showed.** *Unconfirmed.*

  ![The workspaces, with the hub lost](screens/phone/hub-lost.png)

- **The hub screen says how the connection stands and where the phone looks for the hub.** It has a reminder that the hub's computer needs to be awake and online, and the phone too, and no VPN. It has a button to forget the hub and pair again. A hub the phone couldn't forget, such as when the Keychain refuses, stays, since the app would follow it again the next time it starts. The screen says why. Forgetting leaves the phone's key listed on the hub until it's revoked there. *Unconfirmed.*

  **The hub screen.** *Unconfirmed.*

  ![The hub screen](screens/phone/hub.png)


## Workspaces

- **The list, which Back from a chat goes to, has the hub's workspaces, grouped by repository,** each repository's last active first. That's the order the desktop's sidebar lists them in until another is chosen there. Each workspace's row is only its status mark, in its pull request's colour as the hub sends it, and what the desktop's sidebar calls it. That's its title, or its name until it has one. A row of the sidebar starts the same way, so the list is as quick to look down. Its branch is under its title over its chat. Only workspaces that are ready are listed, since one still being made or archived has nothing to open. *Unconfirmed.*
- **A workspace's name is muted until it needs a look, then at full brightness in medium weight,** as in the desktop's sidebar. It needs a look when one of its open chats has a reply nobody has read, or waits on an answer or an approval, as `sidebar/unread.md` says. *Unconfirmed.*

  **A hub's workspaces, with one waiting on an answer.** *Unconfirmed.*

  ![The hub's workspaces](screens/phone/workspaces.png)

  **A hub with no workspace yet.** *Unconfirmed.*

  ![A hub with no workspace](screens/phone/workspaces-none.png)

- **The app opens again on the workspace it was left on, with Back going to the list,** as the owner decided. Someone coming back to the app hasn't always left the chat they had open, since iOS can end the app in the background. It opens on its chat, as tapping it does, once the phone has the hub's workspaces. *Unconfirmed:* it opens on the list once someone has gone back to it, or once the workspace is no longer listed. It stays on what was opened before the hub was reached, such as the hub screen, whose way back is the list. The next time, it opens on that workspace again, since nobody went back from it.
- **Tapping a workspace opens its chat:** the one last worked in, as the desktop opens it on, or with none open, the one the hub finds or starts, on the agent the hub would start a chat on. *Unconfirmed.*
- **A long press on a workspace's row opens its menu, as a right-click on its row in the desktop's sidebar does.** The menu has Mark as read, or Mark as unread, as the desktop's menu would mark it, then Rename… and Regenerate title. Archive is last, in red, after a line. The row lifts over the dimmed list with its menu under it, as `components.md` says. *Unconfirmed.*

  **A workspace's menu, from a long press on its row.** *Unconfirmed.*

  ![A workspace's menu](screens/phone/workspace-menu.png)

- **Archive asks first, in an action sheet, since the phone can't bring a workspace back,** as the owner decided. Where the hub says there's work archiving would lose, it asks again, saying what, before archiving anyway, as the desktop does. With no connection, the sheet stays, and the screen says it couldn't archive, so it can be tried again once the hub's back. *Unconfirmed:* asking again, and the sheet staying.

  **Archiving, asked first.** *Unconfirmed.*

  ![Archiving, asked first](screens/phone/archive-asks.png)

- **Renaming is in a sheet, with the name in a field, selected, so typing replaces it,** and Rename, which an empty name leaves the sheet open for, as no connection does, with what's typed, saying it couldn't rename. The hub tidies what's typed, as it does the desktop's. *Unconfirmed.*

  **Renaming a workspace.** *Unconfirmed.*

  ![Renaming a workspace](screens/phone/renaming.png)
- **`+` starts a workspace in a repository the hub already has,** with the hub's choice of name and branch, as the desktop app does, and opens its chat. Adding a project is done in the desktop app, on any hub. *Unconfirmed.*

  **Choosing which repository to start a workspace in.** *Unconfirmed.*

  ![Starting a workspace](screens/phone/new-workspace.png)


## A chat

- **A chat shows the same transcript as the desktop,** live as the agent works, with what the workspace is called and its branch above it. They change as the hub's record of it does. What the transcript draws from the chat's records, as the desktop's does, follows them too. That's whether the agent is working, what it left running, its subagents' calls, its proposals, and which workspace a pull request it links to is in. Going to that workspace from the chip's menu opens its chat. *Unconfirmed.*

  **A chat whose turn is over.** *Unconfirmed.*

  ![A chat](screens/phone/chat.png)

  **A chat whose agent is at work, with Stop in the arrow's place.** *Unconfirmed.*

  ![A chat with its agent working](screens/phone/chat-working.png)

- **Return makes a new line, and the arrow sends.** The on-screen keyboard's Return only ever types a new line, so sending is a button. The composer grows to six lines. *Unconfirmed.* What's typed is in the body text's lines, and its box, with one line, is as tall as the arrow beside it, 44 points, a large control, as the owner decided, so the two line up.
- **The keyboard corrects what's typed in the composer, and offers words in its suggestion bar,** as in Messages, as the owner decided. A field iOS gives autocorrect always gets the bar, which only the person can turn off, in iOS's keyboard settings. The keyboard capitalizes each sentence's first letter. Other fields, such as the pairing link, get neither. *Unconfirmed:* the capitals.
- **While the agent works, Stop takes the arrow's place for the whole turn,** and ends the turn, as the desktop's Stop does. Once something's typed the arrow shows before it, and sends it to steer the agent, as the desktop's Enter does, since Return can't. So Stop doesn't move while the agent works: once the arrow has sent, what's typed takes its room, and a second tap lands there rather than on Stop, as the owner decided. Once the turn ends, the arrow takes the end again. *Unconfirmed:* the arrow and Stop's order.

  **Something typed, with the arrow ready to send it.** *Unconfirmed.*

  ![A chat with something typed](screens/phone/chat-typing.png)

  **Something typed while the agent works, with the arrow to steer it before Stop.** *Unconfirmed.*

  ![A chat with something typed while its agent works](screens/phone/chat-steering.png)

- **When the agent reports a step checklist, a collapsible full-width strip sits between thin horizontal rules directly above the composer.** It's collapsed by default to the current step and progress count. Tapping it expands the full list in place, scrolling past 200 points, as `chats.md` says. *Unconfirmed.*

  **The steps strip collapsed above the composer while the agent works.** *Unconfirmed.*

  ![The steps strip collapsed on a phone](screens/phone/steps-collapsed.png)

  **The steps strip expanded above the composer.** *Unconfirmed.*

  ![The steps strip expanded on a phone](screens/phone/steps-expanded.png)

- **What the agent asks, a question or leave to use a tool, takes the composer's place,** in the panel the desktop asks it in. The panel has the answers to tap and a line to type another answer, and the arrow sends it. The composer comes back once it's answered. A plan is approved on its card in the transcript. *Unconfirmed.*

  **A question, in the composer's place.** *Unconfirmed.*

  ![A question the agent asks](screens/phone/question.png)

  **Leave to run a command.** *Unconfirmed.*

  ![The agent asking to run a command](screens/phone/tool-use.png)

- **Open, on a subagent's line or a proposal's, shows it over the chat,** as another screen with a way back, where the desktop opens it in a tab beside the chat. A subagent's bar names what it's for, then its kind unless it's the default, and where it stands, over its work, which has no composer. A proposal's screen is its page without the outline, which a phone has no room for beside it, and it's answered there as on the desktop. Opening another shows it in place of the one open, and going back keeps it, so an answer chosen and not sent is still there when it's opened again. A proposal the phone hasn't shown doesn't open by itself, as the desktop's tab does, since that would take the person from what they're reading. *Unconfirmed.*

  **A subagent's work, from its line in the chat.** *Unconfirmed.*

  ![A subagent's work on a phone](screens/phone/subagent.png)

  **A proposal, to answer.** *Unconfirmed.*

  ![A proposal on a phone](screens/phone/proposal.png)

- **A long press on a prompt, a code block or a call opens a menu with Copy first,** as `look.md` says. A menu is needed since nothing rests on them to show the buttons that copy them on the desktop. A long press on a chip opens its menu with Copy link first. What's pressed lifts over the dimmed chat, as `components.md` says, as the owner decided. *Not built:* selecting a reply's text by touch.

  **Copy, from a long press on a code block.** *Unconfirmed.*

  ![A code block's menu on a phone](screens/phone/copy-menu.png)

- *Not built:* the transcript at a handheld's sizes, as `look.md` says, which #2208 has. Until it is, the app sets the space between a reply's lines, and a question's panel, code blocks and calls' lines are a desk's size. Until then too, a code block wraps rather than scrolling sideways, and a table's columns share its width evenly and break a long word, as a proposal's do. Meanwhile the outline's mark and the scrollbar show as they do under a pointer. A question's options are numbered meanwhile, though each number is the option's key, which only a pointer shows.
- **The chat's title opens a menu of the workspace's chats,** where the desktop has a tab for each, as `components.md` says of tabs in a compact layout. It lists each open one, oldest first as the tabs are, with a check on the one shown. Then come New chat, then those closed, under `Closed chats`, most recently closed first with how long ago. Choosing an open chat shows it in this one's place, and choosing a closed one reopens it. New chat starts one on the shown chat's agent, model and effort, as the desktop's New chat does. The menu is 320 points wide, or the screen's width less a margin each side, and a long title is cut short. *Not built:* closing a chat, a chat's mark in the menu, and a workspace's terminals, which #2356 has. *Unconfirmed.*

  **The menu of the workspace's chats.** *Unconfirmed.*

  ![The chat's title menu on a phone](screens/phone/chats-menu.png)

- **What's typed and not sent is kept by the hub for each chat,** as what's typed on the desktop is. It's there after switching chats, leaving the chat or restarting the app, and in every client. One typed in another client since shows in its place, unless what's typed here is still on its way. What's typed with no connection goes once the phone reconnects, and the hub keeps it only if it was typed after what the hub holds, as `chats.md` says. Until then it's only in the app's memory, so it's lost if iOS closes the app first. The owner decided that, rather than the phone keeping a copy. Files the desktop attached to a draft stay in it, though the phone doesn't show them, and a prompt sent from the phone goes without them. *Unconfirmed.*
- **A reply is read once its chat is showing in front,** as on the desktop, as `sidebar/unread.md` says: while the app is in front, and no subagent's or proposal's screen is over the chat. One that comes while another app is in front, or the phone is locked, waits until the app's in front again, and one that comes while the hub can't be reached waits until it can. In the chats menu, another chat that needs a look says why at its row's end, `Unread` or `Waiting`, where the desktop's tab stands out. *Unconfirmed.*
- **What the chat runs with is under what's typed, as on the desktop.** First is the `+` menu, which holds plan mode for an agent that can plan. Then come the model and its effort, as one button that opens one menu with both. The menu offers what the chat's agent is offered where it runs, as the desktop's picker does. Instead it shows `Loading models…`, or what went wrong with Retry, while an agent that finds its models is asked. While plan mode is on, `Plan mode` says so in its copper. The field is in plan mode's copper over its texture, as the desktop's composer is. Each changes once the hub has agreed, and what shows is what the chat's record says. *Not built:* attaching files from the `+` menu, and what switching model costs the chat's cache, which the desktop says while the pointer rests on a model. *Unconfirmed.*

  **The model and its effort, from the button under what's typed.** *Unconfirmed.*

  ![The model picker on a phone](screens/phone/model-menu.png)

  **A chat in plan mode.** *Unconfirmed.*

  ![A chat in plan mode on a phone, its field in copper over plan mode's texture](screens/phone/plan-mode.png)

- **The composer has a microphone, which hears what's said with the app's own model, on the phone.** It works as `chats.md` says of the desktop's microphone: a tap starts it, and Finish dictation or Cancel stops it. Only the composer has one, and an answer, a note on a proposal or a comment on the diff has the keyboard's own dictation. The model, 1.2 GB, is downloaded once dictation is turned on, and on mobile data the phone asks first. It's kept out of iCloud's backups, since it can be downloaded again. An iPhone or iPad has it only where iOS lets the app use at least 2.5 GB of memory. That's because the model takes 1.4 GB at its peak, and iOS counts what the Neural Engine holds for it against the app. While it records, the system silences what else is playing, and lets it go on once it stops. A call ends the recording, as a microphone that stops working does on a Mac. *Unconfirmed:* the 2.5 GB, and silencing what's playing.
- **The microphone is at the end of the row under the field, and Finish dictation takes its spot while it records.** The microphone comes after the model. While it records, Cancel and Finish dictation take that row's place. The owner decided this layout, so the same spot starts and finishes, as on the desktop's bar. The arrow stays while it records, and sends once the last words have gone in, as Enter does on the desktop. That's because the phone's Return types a new line, as the owner decided. What's heard shows dimmed under what's typed, over the fine copper line along the field's bottom, as on the desktop. The field's edge is copper while it records.

  **The microphone, while dictation asks first.** *Unconfirmed.*

  ![A chat's composer with the microphone at the end of the row under it](screens/phone/dictation-microphone.png)

  **Dictating, with what's heard under what's typed.** *Unconfirmed.*

  ![A chat's composer while it's dictated into, with Cancel and Finish dictation under it](screens/phone/dictation.png)
- **Until dictation is ready, a tap on the microphone opens a sheet rather than dictating,** with what the desktop's card says. While dictation asks first, the sheet has the offer, with Turn on and Hide the microphone. While it's on, when the microphone is dimmed, the sheet says how the model stands, with Retry after a failure. While it downloads, the sheet says to keep the app open, since the download stops once iOS suspends the app. The download goes on from there once the app is in front again. The sheet goes once dictation is ready. *Unconfirmed:* the sheet.

  **The offer, from the microphone.** *Unconfirmed.*

  ![The sheet the microphone opens, offering to turn dictation on](screens/phone/dictation-offer.png)

  **Downloading the model.** *Unconfirmed.*

  ![The sheet the microphone opens while dictation's model downloads](screens/phone/dictation-downloading.png)
- **On mobile data, turning dictation on asks in an action sheet whether to download the model now.** Turn on and On in Settings both ask. The sheet has Download now, and Wait for Wi-Fi in Cancel's place. Wait for Wi-Fi turns dictation on and waits, as the owner decided. Putting the sheet away does the same. The download starts once the phone is on Wi-Fi with the app open. Until then the sheet and Settings say it's waiting, with how much has come and Download on mobile data. Download now, or Download on mobile data, holds until dictation is off or the app quits. Nothing's asked once the model is here, since it needs no network. If the phone moves to mobile data while the model downloads, the download stops, keeping what's come. It waits for Wi-Fi again. Another phone's hotspot counts as mobile data, as iOS says it costs. *Unconfirmed:* the action sheet and its words, Wait for Wi-Fi in Cancel's place, putting the sheet away waiting, stopping when Wi-Fi goes, and the hotspot.

  **Choosing On in Settings on mobile data, before the model is here.** *Unconfirmed.*

  ![Settings asking whether to download dictation's model on mobile data](screens/phone/settings-mobile-data.png)

  **Waiting for Wi-Fi, with half the model here.** *Unconfirmed.*

  ![Settings with dictation waiting for Wi-Fi](screens/phone/settings-waiting.png)

  **Turn on, from the microphone, on mobile data.** *Unconfirmed.*

  ![A chat asking whether to download dictation's model on mobile data](screens/phone/dictation-mobile-data.png)

  **The microphone's sheet while dictation waits for Wi-Fi.** *Unconfirmed.*

  ![The sheet the microphone opens while dictation waits for Wi-Fi](screens/phone/dictation-waiting.png)
- **What goes wrong while dictating says so in the banner under the screen's bar, as the phone's other errors do,** in the desktop's words. It says that no speech was heard, that dictation stopped, such as for a call, or that the app may not use the microphone. The last has Open Settings, which opens the app's page in iOS's Settings. It goes once the composer dictates again. *Unconfirmed.*

  **Finishing with nothing said.** *Unconfirmed.*

  ![A chat saying no speech was heard, in the banner under its bar](screens/phone/dictation-nothing-heard.png)
- **A Settings screen, from a gear in the workspaces list's bar, holds what belongs to the phone rather than the hub,** as the owner decided. Its Voice section has Dictation, with Ask first, On and Off, and its language while it isn't off. Both are as `settings.md` says of Voice on the desktop. Then comes how the model stands, in the desktop's words with "this iPhone", in a box. The box's button, such as Delete the model or Retry, is under it, as wide as it, where a thumb finds it. On a phone that can't run the model, the box says so, whatever's chosen, and the composer has no microphone. What's chosen is kept on the phone, and a choice a newer build saved that this one doesn't know is kept as it was. *Unconfirmed:* the box's button under it. *Not built:* Speech, which joins it with conversation mode.

  **Settings, as it first is, asking first, with no model here.** *Unconfirmed.*

  ![The phone's Settings, asking first](screens/phone/settings-asks.png)

  **Settings, with dictation ready.** *Unconfirmed.*

  ![The phone's Settings, with dictation ready](screens/phone/settings.png)

  **Dictation's choices.** *Unconfirmed.*

  ![Dictation's choices in the phone's Settings](screens/phone/settings-menu.png)

  **The languages dictation hears.** *Unconfirmed.*

  ![The languages in the phone's Settings](screens/phone/settings-language.png)

  **Dictation off, with its model kept.** *Unconfirmed.*

  ![The phone's Settings with dictation off and its model kept](screens/phone/settings-off.png)

  **On a phone that can't run the model.** *Unconfirmed.*

  ![The phone's Settings on a phone that can't run dictation's model](screens/phone/settings-cant.png)

- **Dictation's model is loaded only while the app is in front,** and let go of once it's in the background, where iOS soon suspends the app. Letting go of it means the 1.4 GB it takes isn't held for nothing. It's loaded again once the app is back in front, which takes under a second once it's been prepared. Leaving the app for Control Center, or iOS asking for the microphone, doesn't count as the background. *Unconfirmed.*
- *Not built:* the diff.

## How it looks

- **It's the desktop's look, at a handheld's sizes,** with the same theme, colours and status marks. It uses the design system's handheld sizes for text, controls, rows and bars, as the tables in `look.md` give them. Body text is 17 points and code 14, in Menlo as on the Mac. What's tapped is a large control, 44 points tall, as iOS asks. *Not built:* a tap area bigger than what's drawn, so a small control could still be easy to hit. *Unconfirmed.*
- **Every screen has the design system's bar across its top,** as the owner decided. The bar has the screen's name in the middle, what goes back at its start and what's done there at its end. A row that opens another screen has a chevron at its end. `components.md` describes both. *Unconfirmed:* the chevron.
- **A swipe in from the screen's left edge goes where its bar's Back goes,** as in an iPhone's own apps. It goes once it's let go far enough across or quickly enough, as iOS judges it. A thumb can then take a chat back to the list. It does nothing on the list, which has no Back, or under a sheet. The screen stays put while the finger moves, rather than sliding off it. *Unconfirmed.*
- **Choices open as they do in iPhone apps:** a menu beside the button that opened it, a context menu on a long press, and a sheet for a task, as `components.md` says, as the owner decided.
- **What a desk shows while the pointer rests on something shows on a tap,** such as a turn's time and what it took, as `components.md` says, as the owner decided, and a tap anywhere else puts it away. *Not built:* in a sheet. *Unconfirmed:* a tap anywhere else putting it away.

  **A turn's card, from a tap on its time.** *Unconfirmed.*

  ![A turn's card on a phone](screens/phone/turn-card.png)

- **It's always dark, and upright on a phone,** like the desktop app, which has no light theme. *Unconfirmed.*
- **An iPad shows the phone's screens at its own size, turned any way and in a window of any size,** as the owner decided, since iPadOS resizes an app's window whatever the app asks. *Not built:* the regular layout, with the list beside the chat, as `look.md` says.

  **A hub's workspaces, on an iPad on its side.** *Unconfirmed.*

  ![The hub's workspaces on an iPad](screens/phone/ipad-workspaces.png)

  **A chat, on an iPad on its side.** *Unconfirmed.*

  ![A chat on an iPad](screens/phone/ipad-chat.png)

- **The app icon is the desktop's, drawn for iOS:** the working icon's tile filling the canvas, since iOS rounds it, with the fan as big against the tile as on the Mac. `look::phone_icon` draws it, and the gallery checks it against the asset catalog's in `apps/mobile-ios/ios/`. *Unconfirmed.*

![The iPhone app's icon](../../apps/mobile-ios/ios/Assets.xcassets/AppIcon.appiconset/icon-1024.png)
