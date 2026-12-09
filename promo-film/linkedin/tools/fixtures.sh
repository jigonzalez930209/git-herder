#!/usr/bin/env bash
# Build 12 demo repositories (with bare remotes) in $1 for the promo recording.
set -euo pipefail
ROOT=$1; rm -rf "$ROOT"; mkdir -p "$ROOT/remotes" "$ROOT/repos"
export GIT_AUTHOR_NAME="Ana Ruiz" GIT_AUTHOR_EMAIL=ana@example.com GIT_COMMITTER_NAME="Ana Ruiz" GIT_COMMITTER_EMAIL=ana@example.com
export GIT_CONFIG_GLOBAL=/dev/null
T=$(( $(date +%s) - 86400*30 ))
c() { T=$((T+3600*3)); GIT_AUTHOR_DATE="@$T" GIT_COMMITTER_DATE="@$T" git -C "$1" commit -qm "$2"; }
mk() { # name ncommits
  local r="$ROOT/repos/$1"; git init -q -b main "$r"; git -C "$r" config user.name "Ana Ruiz"; git -C "$r" config user.email ana@example.com
  printf '# %s\n' "$1" > "$r/README.md"; mkdir -p "$r/src"
  printf 'pub fn add(a: u32, b: u32) -> u32 {\n    a + b\n}\n' > "$r/src/lib.rs"
  git -C "$r" add -A; c "$r" "chore: initial import"
  local msgs=("feat(api): paginate results" "fix: handle empty config" "refactor: split router" "feat(ui): new settings panel" "docs: usage examples" "perf: cache lookups" "test: cover edge cases" "fix(auth): refresh token race")
  for ((i=0;i<$2;i++)); do echo "change $i" >> "$r/src/notes.txt"; git -C "$r" add -A; c "$r" "${msgs[$((i%8))]}"; done
  git init -q --bare -b main "$ROOT/remotes/$1.git"; git -C "$r" remote add origin "$ROOT/remotes/$1.git"; git -C "$r" push -q -u origin main
}
upstream_commit() { # name: add a commit on the remote via a temp clone
  local t; t=$(mktemp -d); git clone -q "$ROOT/remotes/$1.git" "$t"; echo up >> "$t/UP.md"; git -C "$t" add -A; c "$t" "feat: merged from review"; git -C "$t" push -q; rm -rf "$t"; }
for n in api-gateway web-app billing auth-service mobile-app docs-site infra data-pipeline search notifications design-system cli; do mk $n 14; done
R=$ROOT/repos
# feature branches + merges for a rich graph
for n in web-app api-gateway; do
  git -C $R/$n checkout -qb feature/dark-mode; for i in 1 2 3; do echo $i >> $R/$n/src/theme.rs; git -C $R/$n add -A; c $R/$n "feat(theme): dark palette step $i"; done
  git -C $R/$n checkout -q main; echo m >> $R/$n/src/main.rs; git -C $R/$n add -A; c $R/$n "fix: tidy imports"
  GIT_AUTHOR_DATE="@$T" GIT_COMMITTER_DATE="@$T" git -C $R/$n merge -q --no-ff feature/dark-mode -m "Merge feature/dark-mode"
  git -C $R/$n tag v1.4.0; git -C $R/$n checkout -qb feature/search; echo s >> $R/$n/src/search.rs; git -C $R/$n add -A; c $R/$n "feat(search): fuzzy matching"; git -C $R/$n checkout -q main
  git -C $R/$n push -q origin main
done
# states
echo "local" >> $R/billing/src/notes.txt; git -C $R/billing add -A; c $R/billing "feat: invoice PDFs"; echo x >> $R/billing/src/lib.rs; git -C $R/billing add -A; c $R/billing "fix: rounding"   # ahead 2
upstream_commit auth-service; git -C $R/auth-service fetch -q        # behind 1
upstream_commit mobile-app; git -C $R/mobile-app fetch -q; echo l >> $R/mobile-app/src/lib.rs; git -C $R/mobile-app add -A; c $R/mobile-app "feat: offline mode"  # diverged
printf 'pub fn add(a: u32, b: u32) -> u32 {\n    let s = a + b;\n    s\n}\n' > $R/web-app/src/lib.rs; echo "new" > $R/web-app/src/cache.rs   # changes
printf 'AWS_SECRET_ACCESS_KEY=wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY\n' > $R/infra/.env.production    # secret for warning
echo "draft" >> $R/docs-site/README.md
# conflict
git -C $R/data-pipeline checkout -qb hotfix; echo "a" > $R/data-pipeline/src/lib.rs; git -C $R/data-pipeline add -A; c $R/data-pipeline "fix: overflow"; git -C $R/data-pipeline checkout -q main; echo "b" > $R/data-pipeline/src/lib.rs; git -C $R/data-pipeline add -A; c $R/data-pipeline "fix: widen type"
git -C $R/data-pipeline merge -q hotfix >/dev/null 2>&1 || true
upstream_commit search   # left un-fetched: Fetch all reveals it
upstream_commit notifications
echo done
