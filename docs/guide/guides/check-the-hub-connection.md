# Check the hub connection

On desktop, the hub switcher says **Reconnecting** while Roundhouse tries to reach the hub again. With the sidebar closed, a ring appears beside the sidebar button. You can keep typing. Once the hub catches up, press Send when you’re ready.

If the switcher still says **Updating** once the hub has restarted, the hub is changing how it stores your workspaces and chats to suit a new version. A hub that holds a lot can take minutes. The app opens or catches up by itself once it's done. With the sidebar closed, open the ring beside the sidebar button to see how far it has got, if it knows.

If the switcher says **Offline**, Roundhouse keeps trying. Open the switcher or the amber icon beside the sidebar button and choose **Try again now** to skip the wait.

If [only one chat stops updating](../reference/chats/what-a-chat-shows.md#when-one-chat-stops-updating), retry that chat.

## Check for a slow connection

If a chat slows down, use Performance Stats to see how Roundhouse reaches the selected hub and whether the route changed during the delay.

On desktop, choose **Developer → Show Performance Stats**. On iPhone or iPad, open Settings from the workspace list and tap **Show Performance Stats**. You can also double-tap with four fingers to show or hide the card.

**Overview** shows Roundhouse’s CPU and memory use on this device alongside the download and upload rates for the selected hub.

## See which path carries traffic

Choose **Hub connection**, the fifth icon. Check the hub’s name under the title. **This computer** means the hub runs on the same machine as the app. **Direct IP** reaches the hub at a network address, which can work across the internet too. **Relay** sends data through the named server.

Each path keeps its place in the list. Follow the highlight to see which path the app uses to send data.

- **In use** marks the selected path.
- **Standby** means another path is already open as a backup.
- **Available** means the app can try that path. The attempt might fail.

While the app reconnects, no path is highlighted. Opening the card doesn't start a connection attempt.

## Inspect a delay

1. Choose **Network** to see round-trip time, packet loss and transfer rates. Select a point on a graph to pause there.
2. Switch to **Hub connection** to see the paths at that moment. **Recent changes** shows the last two changes in the five seconds on the graph, newest first. It leaves out changes after the selected point.
3. Choose **Resume** to see the latest readings.

A switch from a relay to direct IP can happen on the same connection. The reconnect count goes up when the app connects again after a drop. Closing the card or switching hubs resets the count.
