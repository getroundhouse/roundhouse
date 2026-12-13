---
published: false
---

# Set up a project on a provider

Your [hub](../concepts/the-hub.md) can offer several ways to run a workspace. For example, a hub on a Mac Studio can run workspaces directly on that Mac or give each one a separate Linux virtual machine. Each way is a **provider**.

You can prepare a base image on a provider that supports one. Install your project's tools and build it once so each new workspace starts with the tools and build output already there.

## Choose a provider

Open **Settings**. Use the [hub switcher](connect-another-hub.md) in the sidebar to choose the hub that owns your [project](../concepts/projects.md). Select the project.

The middle column lists the project’s settings. Choose **Repositories** to see which repositories the project includes. Choose **Machine providers** to see the providers and their latest build results on the right.

Open a provider to see its setup for this project. To switch providers, choose **All machine providers** and open another one.

Switching hubs changes the projects and providers you see throughout the window. Two projects with the same name on different hubs have separate settings.

For preferences that apply to Roundhouse on this device across all hubs, choose **App settings** below the search field. Its pages open in the middle column. You can still choose a hub setting or a project in the sidebar.

The hub lists the providers available to its projects. Each project has its own setup for each provider. If you change the image script for `roundhouse` on **Linux sandbox**, other projects using that provider keep their scripts.

On a provider that gives each workspace a new machine, Roundhouse keeps a copy of a prepared machine called a **base image**. Even without a script, it holds a clone and a worktree of every repository in the project.

On **Local**, workspaces run directly on the hub's computer and use the tools installed there. You can set workspace scripts there too. There's no base image or machine size to choose.

## Ask an agent

Choose **Set up with an agent** on **Linux sandbox**. If the project has no image or script there, Roundhouse first prepares an image with the agent tools and all the repositories. The agent starts in an ordinary workspace on Linux sandbox.

The agent can try the build commands there before it proposes a script. The agent can read the repository folder names, the saved script, the requested size and the end of the latest build log with `get_project`.

You can also ask in a chat you already have in the project.

```prompt
Set up the base image on Linux sandbox so new workspaces can run the tests without building everything from scratch.
```

When the agent calls `update_project`, [review the change](review-a-tool-request.md) in the chat. Check the hub, project and provider. You see the reason, the change and what will happen if you allow it. Only you can approve it, even in Full access. Approval covers that change alone.

Choose **Save and rebuild** to add the script. New workspaces can use the first image while the next one builds. If the script fails, the agent can keep working in the same chat.

## Write an image script

Open the provider and choose **Write a script** under **Base image**. If you already have a script, edit it directly. Choose **Save and build** for the first image or **Save and rebuild** to replace one. Roundhouse runs image, setup and archive scripts with Bash. The image script runs once per build, after all the repositories are ready. It starts in the folder containing the worktrees, even when there's only one.

For a project with `api` and `web`, you could run a script kept in `api` to install shared tools, then build both repositories in order.

```sh
set -e
(cd api && ./tools/install.sh && cargo build)
(cd web && pnpm install && pnpm build)
```

Use the folder names shown with the script. [Adding another repository with the same name](../concepts/projects.md#multi-repo-projects) can change them. On microsandbox the script runs as the sandbox's user, who can use `sudo` without a password.

> [!WARNING]
> Keep keys and logins out of the image. Every workspace on this provider gets a copy.

## What each workspace runs

Use **Workspace scripts** for things that depend on the workspace. The setup script runs after the workspace checks out its branch. It could write the workspace's port to `.env.local`. The archive script can clean up what setup started. Each script you save here takes the place of the corresponding [repository script](../get-started/set-up-your-repository.md) on this provider. Clear the field and save to use the repository script again.

## When a new image takes over

On providers that offer different sizes, open **Workspace size** and choose **Add size…**. Enter a whole number of CPUs and memory in GiB. For example, enter `3` and `5.5` to request three CPUs and 5.5 GiB of memory. The provider may use the nearest size it offers.

Roundhouse remembers these choices for this project on this provider. Choose **Provider default** to use the provider’s own sizing again. You can switch back to a saved size later.

Saving a new image script or changing the size starts a build. **Rebuild** starts one with the saved settings. If there's no image when you make the first workspace, it waits for one to build. You can follow the build log while you wait.

Once an image is ready, new workspaces use it while the next one builds. A successful build takes over for future workspaces. Existing workspaces keep their machines.

In **Build history**, compare each build’s revisions, status, duration and size. **In use** marks the image new workspaces copy. **On disk** shows the space the provider reported when it built the image. Images can share disk space, so deleting one may free less than the size shown.

Open **…** at the right of a build to see its actions.

- **View build log** shows the output under the build. Choose **Close log** from the same menu to hide it. The log stays available after you delete an image.
- **Roll back** lets you choose another available image for new workspaces. Confirm with **Use this image**.
- **Delete image** asks you to confirm before removing the image. If you delete the image in use, new workspaces use the newest remaining image. If you delete the last image, the next workspace waits for a new build.

Rolling back or deleting an image leaves existing workspaces and the saved script unchanged.

Making a workspace also starts a fresh build in the background if the image is a week old. After a day, it does so if you start from a repository's default branch and that branch has moved on.

## If a build fails

In **Build history**, open **…** beside the failed build and choose **View build log** to see where it stopped.

If the first image fails before a script runs, check the error in the log. For example, the provider might lack permission to create a machine, or a repository might be inaccessible. Correct the problem and retry. Until an image is ready, the project can't start a workspace on that provider.

If a rebuild fails in the image script, the last good image stays in use. You can retry the build, edit the script or choose **Fix with an agent**.
