# Releasing

1. Move the `[Unreleased]` notes of `CHANGELOG.md` to `## [x.y.z] — date` and set the
   version in `Cargo.toml`.
2. Merge to `main`, then tag that commit `vx.y.z` and push the tag.

The **Release** workflow makes the packages of the three systems and, only when all of them
are uploaded, `latest.json`. Installed copies read that file: until it is there, they do
not see the new version. If one system fails, run its failed jobs again.

To try the packaging without publishing anything, run the workflow by hand with a commit as
the tag and *upload* off.

## Signing updates

`scripts/update-key.sh <folder>` makes the pair of keys once. Commit the public one
(`packaging/update-key.pub`) and keep the private one as the secret
`GIT_HERDER_UPDATE_KEY`: the workflow then signs `latest.json`, and versions with that key
refuse anything else. Without a key, updates are protected by HTTPS and their SHA-256.

Keep a copy of the private key: without it, installed copies cannot be updated again.

## Trying an update

`GIT_HERDER_UPDATE_MANIFEST=http://127.0.0.1:8000/latest.json git-herder` reads another
manifest. Development builds only look for updates from the *Help* menu.
