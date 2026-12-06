# Pairing devices, and connecting to hubs

Your hub is the program that holds your workspaces and runs their agents. It runs on the hub's machine, which is this Mac or another machine, such as a server. Pairing another device, such as an iPhone or another computer, lets you use the hub from it, and to that device it's then a paired hub.

- **You pair a device with your hub by opening a link that works once.** On the hub's machine, choose Pair a device with this Mac… in the hub switcher, as `sidebar.md` says, or run `roundhouse device pair`. Either gives the link and a QR code that holds it. Scan the code with the iPhone. On another computer, choose Connect another hub… in its hub switcher, and paste the link there. The link works for the first device that pairs with it, for ten minutes at most.
- **On the hub's machine, you can list the paired devices and revoke any of them.** `roundhouse device list` lists each device that has paired. `roundhouse device revoke`, given a device's name or the start of its ID, disconnects that device at once. The hub then refuses it until it pairs again.
- **Pairing a device trusts it with the hub's machine.** From a paired device, you can work in every workspace, change the hub's settings and accounts, and open a workspace's terminals, which run a shell on the hub's machine. You can update a hub installed as a service, as `updates.md` says. Pairing and revoking devices, and stopping and restarting the hub, are only on the hub's machine, though the hub would let a paired device do them too.
- **A paired device reaches its hub wherever both have the internet.** The hub's machine has to be awake, and neither machine needs a VPN or an open port.

| File | Covers |
|---|---|
| `hubs/connecting.md` | How each app stays connected to its hub, what it does while it isn't, and a protocol break between them |
