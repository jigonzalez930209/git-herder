# AI assistant

An **optional** assistant that drafts and explains. It is **off by default** and nothing
leaves your computer until you turn it on *and* allow each repository.

## Turn it on

*Settings → AI*:

| Setting | Meaning |
|---|---|
| **Enable the AI assistant** | Off by default. |
| **Provider** | **Ollama (local)**, an **OpenAI-compatible server** (llama.cpp, LM Studio, vLLM…) or the **Claude API**. |
| **Server URL** / **Model** | Empty = the provider's default (`http://localhost:11434` / `llama3.2` for Ollama; `claude-opus-5-5` for the Claude API). |
| **API key variable** | The *name* of the environment variable that holds your key (e.g. `ANTHROPIC_API_KEY`). The key itself is never saved by Git Herder. |

With a local model everything stays on this computer.

## What it does

| Where | Button | Result |
|---|---|---|
| Changes view, commit box | **Draft with AI** | A commit message for the staged changes, in the message box for you to edit. |
| Pull requests view | **Draft title with AI** | A title for the commits not pushed yet, in the *New pull request* prompt. |
| Commit view | **Explain with AI** | What the commit changes and why, in a window. |
| Merge conflict | **Explain conflict with AI** | What each side changed and how they could be combined. |
| Workspace dashboard | **Ask** (e.g. *when did we change the retry delay?*) | Fills the search fields (text, *In changes*, path); you check them and press **Search**. |

Answers are drafts: read them before relying on them.

## Privacy

- The first request in a repository asks **Allow for this repository**; *Cancel* sends
  nothing. The choice is kept per repository.
- **Untrusted repositories** are never sent.
- Files the [secret scan](../safety/secrets.md) flags and **`.env` files** are never sent;
  a notice lists what was left out (also when a diff is too long to send whole).
- Requests go through `curl`, with the URL, key and body in a private temporary file —
  never on the command line. API keys require `https://` (`http://` is only permitted
  for loopback/localhost endpoints).
