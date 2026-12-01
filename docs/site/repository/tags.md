# Tags

Tags mark specific commits, usually releases (`v1.2.0`).

## Create

Right-click a commit in the graph → **New tag here…**

![New tag dialog](/images/dialog-new-tag.png)

| Field | Effect | Equivalent Git |
|---|---|---|
| **Tag name** only | Lightweight tag (just a name). | `git tag v1.2.0 a1b2c3` |
| **Tag name** + **Message** | Annotated tag, with author, date and message. Recommended for releases. | `git tag -a v1.2.0 -m "Release 1.2.0" a1b2c3` |

## Manage

The **Tags** view lists every tag:

| Action | What it does | Equivalent Git |
|---|---|---|
| **Push** | Publishes the tag to the remote. | `git push origin v1.2.0` |
| **Delete** | Deletes the local tag. | `git tag -d v1.2.0` |

To push all tags at once use **Push tags** in the Changes view's **…** menu
(`git push --tags`).

Tags show as yellow badges in the graph; *Filters → Hide tags* hides them.

## Example: release

1. Select the release commit on `main` → **New tag here…** → `v1.3.0`, message
   `Release 1.3.0`.
2. **Tags** → `v1.3.0` → **Push**. (In this project, pushing a `v*` tag starts the
   release build.)
