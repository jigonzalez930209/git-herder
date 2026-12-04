# UI/UX Redesign Roadmap (1.5.0)

Status: **planned** — ready for implementation on `release/1.5.0` (after security hardening).

## 1. Goals & Diagnosis

Git Herder has grown across 16+ phases, plugins, multi-window support, workspace tools, AI and read-only mode. The core capabilities are strong, but feature accretion created layout pressure and fragmented entry points:

- **Wrong default landing tab:** `InspectorTab::General` (analytics/disk charts) is `#[default]` (`crates/app-desktop/src/state.rs`). Newly opened repositories land on cold analytics instead of `Changes` (when dirty) or `Commit` (when clean).
- **Horizontal squeeze at 1280×800 and 1440×900:** With the right column clamped to `>= 45%`, the graph column (~578 pt at 1280×800) overflows default columns (614–664 pt), forcing permanent horizontal scrollbars (`graph/table.rs`). Meanwhile, the 12-control `horizontal_wrapped` graph toolbar wraps onto 2–3 rows (`graph/mod.rs`), leaving ~150–180 pt for the diff viewer in `Changes` when the console is open.
- **12-tab Activity Bar without hierarchy:** `InspectorTab::ALL` (`ui/activity.rs`) stacks 12 undifferentiated icons (shrinking to 24 pt targets on short windows), has no `Ctrl+1..N` shortcuts, shows badges only on `Changes`, hides Submodules/LFS inside `Worktrees`, and dumps 6 unrelated workflows into `Tools`.
- **Duplicated UI & visual bugs:**
  - Sync controls exist in 4 places (`graph/sync.rs` lacks the `⋯` overflow menu that `changes.rs` has).
  - Double in-progress sequencer banner (`banners.rs` + `changes.rs`).
  - Double bulk progress UI (inline bar in `chrome.rs` + modal in `dialogs/mod.rs`).
  - Static active-tab color stripe bug in `chrome.rs:276-283` (`160.0 * 0.0`).
- **Buried power features & fragmented settings:**
  - All 5 Workspace Systems are collapsed inside a `default_open(false)` header in `workspace_panel.rs`, and `dashboard.rs` lacks an outer `ScrollArea` (pushing the repo table off-screen).
  - Per-Repo Settings is only reachable via sidebar right-click; Settings, Plugins, Shortcuts and Repo Settings live in 4 separate windows, with AI buried in *Settings → Privacy*.
  - Multi-field prompts float a disconnected `egui::Area` at a hardcoded offset (`dialogs/forms.rs:29-40`).

---

## 2. Four-Wave Implementation Roadmap

Each wave is independently mergeable and testable.

### Wave 1 — Quick Wins & Bug Fixes
- **Active-tab color stripe:** Fix the tab index offset calculation in `crates/app-desktop/src/ui/chrome.rs:276-283`.
- **Remove duplicate sequencer banner:** Delete the redundant `crisol::banner` inside `changes_tab` (`crates/app-desktop/src/ui/inspector/changes.rs:259-276`); rely on `banners::repo_banners`.
- **Remove duplicate bulk progress modal:** Keep the inline progress bar (`chrome.rs:306-317`) and remove the simultaneous modal (`dialogs/mod.rs:338-348`).
- **Smart default `InspectorTab`:** Default to `InspectorTab::Changes` when the repository is dirty, else `InspectorTab::Commit` (`state.rs`, `app/tabs.rs`).
- **Surface Per-Repo Settings:** Add `Cmd::RepoSettings(Some(id))` to the `Repo` title menu (`chrome.rs`), Command Palette (`dialogs/mod.rs`), and the `Overview`/`General` header (`metrics.rs`).
- **Auto-load lazy inspector views:** Automatically trigger the read-only load on first open/expand for `Radar` (`inspector/radar.rs`), `Reflog` (`inspector/reflog.rs`), and `Hooks` (`inspector/hooks.rs`) instead of showing an empty panel with a manual *Load* button.
- **Saved View indicator:** Show the active saved view name as a dismissible chip in the sidebar filter strip (`sidebar.rs`, `sidebar_views.rs`).

### Wave 2 — Single Repo Action Bar & 1-Row Responsive Graph Toolbar
- **Single authoritative sync bar:** Move the `⋯` sync overflow menu (*Force with lease*, *Push tags*, *Pull strategies*, *Stash*, *Undo* from `changes.rs:191-243`) next to `graph/sync.rs:72-127` and remove `sync_bar` from `changes_tab` (+~32 pt vertical space for diffs).
- **1-row graph toolbar:** Merge `Search` and `Go to` (or bind `Go to` to `Ctrl+G`/Palette) and move `Compact` + `Collapse merged` into the `Filters` popover with an active-filter count badge (`graph/mod.rs`).
- **Responsive graph columns:** Auto-hide `Date` when `ui.available_width() < 620.0` unless the user explicitly pinned column widths (`graph/table.rs`, `graph/header.rs`).

### Wave 3 — Grouped Activity Bar (6–7 Views) & Tabbed Dashboard
- **Grouped Activity Bar (`state.rs`, `ui/activity.rs`, `ui/inspector/mod.rs`):** Consolidate the 12 tabs into 2 visual clusters separated by a divider:
  - *Primary workflow (top):* `Changes`, `Commit`, `Refs` (segmented sub-tabs: `Branches | Tags | Stashes | Remotes`), `PullRequests` (with badge), `Radar` (with conflict count badge).
  - *Repo & ops (bottom):* `Overview` (Metrics + Maintenance + Repo Settings button), `Tools` (segmented sub-tabs: `Reflog | Rebase/Bisect | Range Diff | Hooks | Worktrees & LFS`).
- **Keyboard shortcuts:** Add `Ctrl+1`..`Ctrl+7` (`When::RepoTab` in `app/keys.rs`) to switch inspector views directly.
- **Tabbed Dashboard (`ui/dashboard.rs`, `ui/workspace_panel.rs`):** Add a 3-tab strip (`Overview` | `Search & Activity` | `Workspace`) with an outer `ScrollArea`, lay out Workspace Systems in a 2-column grid instead of one collapsed header, and expose *Bulk actions* in the Command Palette (`dialogs/mod.rs`).

### Wave 4 — Unified Settings, Multi-Field Dialogs & Interactive Status Bar
- **Unified `SettingsDialog`:** Expand `crisol::SettingsDialog` tabs (`dialogs/windows.rs`) to include `General`, `Git`, `Terminal`, `AI`, `Plugins`, `Privacy`, and `Shortcuts` — retiring standalone `plugins.rs` and `shortcuts` windows (`Ctrl+K` opens Settings directly to `Shortcuts`).
- **Proper multi-field prompts:** Replace the floating `prompt-second` `egui::Area` (`dialogs/forms.rs:29-40`) with a unified multi-field `egui::Window` (matching `clone_dialog`).
- **Explicit *Simulate…* action:** Add an explicit *Simulate…* / *Preview before running* entry to merge/rebase/reset context menus (`graph/menu.rs`, `inspector/resources.rs`).
- **Interactive Status Bar (`chrome.rs:415-498`):** Make key status segments clickable (branch → `Refs`, queue → `Git Output`, `LFS` → `LFS`, `Read-only` → details/install guide).

---

## 3. Verification & Constraints

- **File size:** Every Rust file must stay `<= 500` lines (`bash scripts/check-file-size.sh`).
- **Accessibility & E2E:** `cargo test -p git-herder --test a11y --test ui_smoke --test e2e_read_only --test e2e_plugins`.
- **Layout probes:** Verify no horizontal scrollbar at `1280×800` and `1440×900` via layout probes in `egui_kittest` (no PNG comparisons).
- **Quality gate:** `cargo fmt --all --check`, `cargo clippy --workspace --all-targets --all-features -- -D warnings`, `cargo deny check`, `cargo test --workspace --all-features`.
