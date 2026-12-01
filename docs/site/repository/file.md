# File history and blame

The **File** view answers two questions about a single file: *how did it get here?*
(history) and *who wrote each line?* (blame).

Open it from:

- the context menu of a file in **Changes** or **Commit** (**File history**, **Blame**);
- the **File** view itself: type a path such as `src/main.rs` and press **File history**
  or **Blame**.

## File history

Lists every commit that touched the file, following renames, with hash, message, author
and date. Click a commit to see it in the graph and its details in **Commit**.

Equivalent Git: `git log --follow -- src/main.rs`.

## Blame

Shows the file line by line with the commit, author and date that last changed each
line.

Equivalent Git: `git blame src/main.rs`.

## Example: why is this check here?

1. Right-click `src/auth.rs` → **Blame**.
2. Find the line; note its commit.
3. Click it to read the commit message (and the linked issue) that introduced it.
