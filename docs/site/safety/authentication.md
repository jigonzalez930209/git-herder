# Authentication

Git Herder has **no accounts and stores no credentials**. It runs your `git`, so
authentication works exactly as it does in your terminal:

- **SSH**: `~/.ssh/config` and your `ssh-agent` (or Pageant / the macOS keychain).
- **HTTPS**: your Git credential helper (Git Credential Manager, `osxkeychain`,
  `libsecret`, `store`…).
- **Signing**: your GPG or SSH signing keys.

## When a password or 2FA is needed

Commands launched by the app run in the background and cannot answer prompts. When a
remote asks for a password, a key passphrase or a 2FA code, the command fails with
*authentication required* and a banner offers **Run in terminal**: the same command runs
in the [integrated terminal](../app/console.md), where you type the answer. Once your
credential helper or agent has it, the buttons work again.

## Set up once

### SSH

```sh
ssh-keygen -t ed25519 -C "you@example.com"
ssh-add ~/.ssh/id_ed25519
ssh -T git@github.com        # test
```

Add the public key (`~/.ssh/id_ed25519.pub`) to your Git host.

### HTTPS with a credential helper

```sh
# Windows / macOS / Linux with Git Credential Manager
git config --global credential.helper manager
# macOS keychain
git config --global credential.helper osxkeychain
# Linux (libsecret)
git config --global credential.helper /usr/lib/git-core/git-credential-libsecret
```

## Troubleshooting

| Symptom | Check |
|---|---|
| *authentication required* | `ssh-add -l` lists your key; `git fetch` works in a normal terminal. |
| HTTPS asks every time | Configure a credential helper (above). |
| Signed commits fail | `git config commit.gpgsign`, `gpg.format`, `user.signingkey`; test `git commit -S` in the terminal. |
| Works in the terminal but not in the app on macOS | Apps started from the Dock may not see your shell's `SSH_AUTH_SOCK`; use the macOS keychain with `ssh-add --apple-use-keychain`. |
