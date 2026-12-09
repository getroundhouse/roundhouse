# A tool server is one project's, or every project's

**Status:** Decided. *Not built:* managing a project's servers in an app, so each server the desktop app adds is in every project.
**First recorded:** 2026-12-09, in #3541.

A person keeps a client's Linear out of a personal project, so tool servers are managed on a project: a server is added to one project, which alone has it. A workspace's agents have its project's servers and those every project has, and no others.

The server is the hub's, as [hub-holds-tool-servers.md](hub-holds-tool-servers.md) has it, with one name, one URL and one key or sign-in.

Each project's record lists the servers it has, and a server's record doesn't say which projects have it.

The hub sends each workspace's worker only the servers its project has, so a key or access token reaches only the machines of projects that have its server. A worker that asks about another project's server is answered as about one the hub doesn't have.

No two servers that one project has share what agents call them. Two in different projects can.

A server added without a project is in every project, those added later too. Each server kept before this is one, and so is each the desktop app adds. Adding one to a project is a request of another kind, which a hub from before this refuses. No request moves a server from one project to every project, or back.

The hub keeps which project has a server in a table of projects and servers, which could hold several projects for one server. No request puts a server in a second project.

## Chosen over

- **Every server in every project.** An agent in any project could read and change what any server reaches.
- **A server that several named projects share.** It's a third case to explain and to draw, beside one project's and every project's. An edit, a removal or a sign-in that ends would reach projects the person isn't looking at. A client with several repositories is better served by a project that holds them all.
- **Names that no two servers of a hub share.** A person with two clients couldn't call each one's server "Linear".
- **A server's record that lists its projects.** It would say from the server's side what a person manages from the project's.
- **A project named in a field of the request that adds a server.** A hub from before would ignore the field, add the server to every project and send its key to every project's machines.

## What it costs

- **The same service in two projects is added and signed in to twice,** unless every project has it.
- **A server every project has acts as one account in all of them,** and an edit to it changes it in each.
- **A project's machines still have the key or access token of each of its servers,** where an agent with full access might reach it.
- **Adding or removing a server changes its record and each of its projects' records,** which a client is told of one after another, leaving out a listed server it doesn't hold yet.
- **A server whose project goes is left in none,** and nothing says what becomes of it, since no project can be removed.
- **A server every project has stays so until it's removed,** whatever an app that manages a project's servers does with those.
