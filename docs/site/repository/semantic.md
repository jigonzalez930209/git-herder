# Semantic Git

Git Herder reads the code of **Rust, Python, JavaScript, TypeScript, Go, Java and C#**
files (with [tree-sitter](https://tree-sitter.github.io)) so history can be told in
terms of functions and types, not only lines. Other languages keep the normal line
diff.

## What a commit did

The [Commit view](commit-details.md) starts with **What changed, by function and type**:

| You read | Meaning |
|---|---|
| *parse moved to src/lexer.rs* / *moved here from…* | The same function now lives in another file. |
| *parse renamed to tokenize* | Same logic, new name. |
| *run: signature changed* | Its parameters or return type changed. |
| *run: logic changed* | Its body changed. |
| *fmt: formatting only* (greyed) | Only whitespace or comments changed. |
| *added* / *removed* | New or deleted. |

## A file's functions

In the [File view](file.md), type a path and press **Symbols**: every function and type
of the file, **riskiest first** (the bar is how many commits changed its logic), with
**who changed its logic last** — a *semantic blame* that ignores reformatting and moves.
Click one to see its **timeline**: created, signature changed, logic changed,
reformatted — across file renames (*as src/old.rs*) and moves (*moved from…*).

## Conflicts after a refactor

When one side of a merge **moved or renamed** a function and the other side **changed**
it, the [conflict view](conflicts.md) says so (*ours renamed parse to tokenize; theirs
changed it*) and offers **Copy the changed version** to apply it where the function
lives now.
