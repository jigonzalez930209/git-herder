# Secret scan

Before a **commit** and before a **push**, Git Herder scans what is about to be recorded
or sent:

- a commit: the staged changes (with *Commit all*, also unstaged changes and new files);
- a push: the commits not on the upstream yet.

It looks for **private keys**, **AWS / GitHub / GitLab / Slack / Stripe / Google keys**,
**JSON Web Tokens**, **passwords in URLs** (`https://user:pass@host`), assignments like
`password = "…"` or `api_key: "…"` (placeholders such as `changeme`, `${VAR}` or
`<your-key>` are ignored) and **`.env` files** (`.env.example` and templates are fine).

When something is found the operation **does not run**. The *Possible secrets* window
lists each finding — rule, file, line and the line with the secret masked — and offers:

| Button | Effect |
|---|---|
| **Unstage file** | Takes the file out of the commit. |
| **Ignore file** | Unstages it and adds it to `.gitignore`. |
| **Continue anyway** | Runs the commit / push as it is (only for values you know are not real secrets). |
| **Cancel** | Nothing happens. |

A secret that reached a remote must be treated as leaked: revoke it, removing it from
history is not enough.

A known test value can be marked on its own line with `githerder:allow-secret`. The scan
can be turned off in *Settings → Git → Commits → Scan for secrets before commit and
push*. Bulk pushes from the dashboard are not scanned yet.
