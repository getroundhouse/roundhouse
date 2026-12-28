# Customize your model choices

On desktop, choose which models each level uses, how fast they run and which level to start new workspaces on. Your choices apply across projects on the same hub.

![Model settings with three choices at level 4](../../spec/screens/model-settings.png)

Models lists choices from the agents you’ve connected. When you connect another agent, its choices appear in their places in the order.

## Choose a starting level

Open **Settings → Models** and select **New workspaces**. The menu shows the first choice at each level. Choose the level you want to start with.

To preview which models are available on a particular machine, open the model picker in a chat or a new workspace and select **Manage models…**. The **New workspaces** menu now shows what each level would use on that machine.

You can still [choose any available model](choose-a-model.md) in the composer. Changing your starting level leaves your scale and existing chats alone.

## Change the order

Choose a level on the left. Drag the models on the right into the order you prefer. To move a model straight to the top, open its **…** menu and choose **Make default**. Roundhouse skips unavailable choices and keeps their place.

For example, put Opus High above Astra High at level 4. When you choose 4, Roundhouse tries Opus first. If the account you’re using can’t run Opus, Roundhouse tries Astra next.

Existing chats keep their selected model, including on the next turn. To use the new order in a chat, click the level number again in the composer. Queued prompts keep their original choices.

Select **Add model…** to search across agents and choose an effort. Each combination of agent, model and effort belongs to at most one level. You can move it to another level or edit it in place.

Use **Add level…** to expand the scale up to seven levels. When you reorder levels, new workspaces follow the same group of models to its new number. Choose another starting level before removing that group.

Your first edit to a level makes a custom copy of the whole scale. You manage that copy from then on. **Use Roundhouse levels…** discards your edits and returns to the current recommendations. You’ll see where new workspaces will start before you confirm.

## Set a model’s usual speed

Select **Manage speeds**. Choose a speed for a model and agent. It applies at every effort. Use **Faster only** to find the speeds you’ve changed. When an account can’t use your preferred speed, Roundhouse tries the next slower speed it supports or Standard. Your preference stays in place.

Changing speeds leaves the scale alone. Returning to Roundhouse levels keeps your speed preferences.
