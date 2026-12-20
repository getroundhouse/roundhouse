# Archive a project

Archive a project to take it out of the sidebar and keep its settings, branches and chat history. You can still find its workspaces on Home and read their chats in [Search](search.md).

## Put a project away

In **Settings**, choose the project under **Projects**. On **General**, click **Archive project**.

This [archives the project’s workspaces](archive-and-restore.md) and removes their worktrees. If you have unfinished work, choose **Cancel** and check the project before you continue.

**Discard and archive** applies to all the project’s active workspaces when you confirm. On a temporary machine, that can include [commits you haven’t pushed](archive-and-restore.md#what-it-keeps-and-what-goes).

If a workspace can’t be archived, the project stays active. When you try again, Roundhouse skips the workspaces it already archived.

## Bring it back

In **Settings**, point at the **Projects** heading or use Tab to reach **Archived**. Click **Archived**, then **Restore** beside the project. The project returns to the sidebar with its repositories and settings. Its workspaces stay archived until you restore them individually.

You can also start with a workspace on Home. If its project is archived, Roundhouse asks to bring the project back along with that workspace.

## Take one repository out

In the project’s **Repositories** settings, open **…** beside the repository and choose **Remove from project**. To change several at once, click **Manage repositories**, untick the ones you want to remove and click **Save**.

Roundhouse archives each workspace that uses a removed repository, even if the workspace also uses a repository you’re keeping. Other projects that use the same repository stay as they are.

Every project needs a repository. You can replace the last one in the same save, or archive the project.

Removing a repository leaves its folder or managed clone in place. If you restore a workspace that needs it, Roundhouse asks to add the repository back to the project.

## Delete permanently

Only archived projects and workspaces have **Delete permanently** in their **…** menu. For a project, open **Archived** in Settings. For a single workspace, open its history on Home and look beside **Restore workspace**.

Deleting a workspace erases its chats and saved files. Deleting a project also deletes all its workspaces and settings. Roundhouse removes [MCP connections](../reference/settings.md#mcp-servers) used only by that project, including their saved keys and sign-ins. It keeps connections other projects use.

Roundhouse leaves folders you chose and repositories on GitHub alone.

> [!WARNING]
> You can’t undo a deletion. Deleting a project removes its managed clones. Older clones shared by projects stay while another project’s workspaces use them. Deleting a workspace can also erase commits Roundhouse saved for you when it archived the workspace. Push any commits you want to keep first.
