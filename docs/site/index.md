---
layout: home

hero:
  name: Git Herder
  text: All your Git repositories, one native window.
  tagline: A fast, private, multi-repository Git manager written in Rust. Your Git, your keys, no accounts.
  image:
    src: /git-herder.svg
    alt: Git Herder
  actions:
    - theme: brand
      text: Get started
      link: /getting-started/installation
    - theme: alt
      text: Read the guide
      link: /guide/introduction
    - theme: alt
      text: Download
      link: https://github.com/jigonzalez930209/git-herder/releases

features:
  - icon: 🗂️
    title: Many repositories at a glance
    details: A sidebar with every repository, its branch, changes, unpushed and unpulled commits, groups, colors and filters. A dashboard with bulk fetch and pull.
    link: /workspace/sidebar
  - icon: 🌿
    title: Commit graph
    details: Branch lanes, ref badges, search, filters and a full context menu — checkout, merge, rebase, cherry-pick, revert, reset, compare.
    link: /repository/graph
  - icon: ✂️
    title: Stage down to a single line
    details: Stage or discard files, hunks or individual lines. Unified or side-by-side diffs with word highlights and image previews.
    link: /repository/changes
  - icon: 🔄
    title: Fetch, pull and push with badges
    details: Counts of commits to pull and push on the current branch and on others. Automatic fetch on start-up.
    link: /repository/sync
  - icon: ↩️
    title: Never lose work
    details: Confirmations for destructive actions and an undo journal backed by backup refs, file backups and safety stashes.
    link: /safety/undo
  - icon: 🔒
    title: Safe and private
    details: Untrusted repositories cannot run programs through their config. No telemetry, no stored credentials — uses your own Git setup.
    link: /safety/trust
  - icon: 📊
    title: Metrics and health
    details: Disk usage, commit frequency, activity heatmap, churn, authors, and alerts for large files, merged branches and a fragmented .git.
    link: /repository/general
  - icon: ⚡
    title: Sequential Git queue
    details: One prioritized queue for every Git command — dozens of repositories never start a burst of processes, and what you click runs first.
    link: /app/queue
  - icon: 🖥️
    title: Integrated terminal
    details: A real PTY terminal per repository, a log of every Git command with its duration and exit code, and the operations journal.
    link: /app/console
---

<div class="hero-video-wrap"><video class="hero-video" autoplay muted loop playsinline preload="auto" poster="/videos/git-herder-promo-poster.jpg" src="/videos/git-herder-promo.mp4" aria-label="Git Herder in action: repositories, fetch, graph, commit, undo, secret guard and themes"></video></div>

<style>
.hero-video { display: block; width: 100%; max-width: 540px; margin: 24px auto; border-radius: 12px; background: #0d1117; aspect-ratio: 4 / 5; }
</style>
