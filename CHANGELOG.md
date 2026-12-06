# Changelog

All notable changes to Git Herder. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/); versions follow SemVer.

## [Unreleased]

## [0.1.1] — 2026-12-06

### Fixed
- **Settings** showed two nested scroll bars: the dialog already scrolls its content,
  so the inner scroll area is gone.
- **Text centred optically in pills and badges**: branch/tag pills in the graph, sync
  and activity-bar counters, sidebar status badges and the drag-and-drop label centre
  the cap height and the ink of the label, not its line box (which includes descender
  space), so the text no longer sits high or low inside its ring.
- **Small buttons** (*Stage all*, *Discard all*, *Run*, *Open*…) keep one point above and
  below the label instead of the frame touching the text.
- **Settings tabs** are left-aligned and centred in their row (crisol 1.16.5).

## [0.1.0] — 2026-12-05

First public release. Everything it includes is listed in
[Features](https://jigonzalez930209.github.io/git-herder/project/features).
