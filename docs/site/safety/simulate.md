# Simulate before you act

Merges, rebases (also interactive ones), cherry-picks, reverts and resets **show their
exact result before they change anything**. Git Herder runs the operation — with the
same code — in a throw-away copy of the repository (`git clone --shared`: its own
branches, index and files; nothing in your repository is touched), then shows:

- a plain-language summary: *3 commits rewritten, 1 of them already pushed, 2 files
  would conflict*;
- your branch **before** and **after**, each commit marked **kept**, **rewritten** (same
  change, new commit), **dropped** or **new**;
- the files where it would stop with conflicts, or why it would fail;
- the Git command it will run (learn Git while using the app).

**Run it** runs it exactly as shown (the preview counts as the confirmation);
**Cancel** leaves everything as it was. Rewriting commits that are already pushed is
called out: everyone who has them will need to rebase.

While you write a commit with staged changes, the graph shows it as a **ghost** on the
*Uncommitted changes* row (*next commit: feat: add login (3 files)*).

Turn previews off in *Settings → Git → Preview risky operations first*. The copies are
deleted right after; any left behind by a crash are removed the next time the app
starts.
