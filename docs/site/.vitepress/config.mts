import { defineConfig } from 'vitepress'

const repo = 'https://github.com/jigonzalez930209/git-herder'

export default defineConfig({
  title: 'Git Herder',
  description: 'Native multi-repository Git manager written in Rust.',
  // Served from https://jigonzalez930209.github.io/git-herder/
  base: '/git-herder/',
  cleanUrls: true,
  lastUpdated: true,
  head: [['link', { rel: 'icon', type: 'image/svg+xml', href: '/git-herder/git-herder-small.svg' }]],
  themeConfig: {
    logo: '/git-herder-small.svg',
    nav: [
      { text: 'Guide', link: '/guide/introduction' },
      { text: 'Settings', link: '/app/settings' },
      { text: 'Shortcuts', link: '/app/shortcuts' },
      { text: 'Features', link: '/project/features' },
      { text: 'Changelog', link: '/project/changelog' },
      { text: 'Download', link: `${repo}/releases` },
    ],
    sidebar: [
      {
        text: 'Getting started',
        items: [
          { text: 'Introduction', link: '/guide/introduction' },
          { text: 'Installation', link: '/getting-started/installation' },
          { text: 'First steps', link: '/getting-started/first-steps' },
          { text: 'The window at a glance', link: '/getting-started/interface' },
        ],
      },
      {
        text: 'Workspace',
        items: [
          { text: 'Repositories, groups and the sidebar', link: '/workspace/sidebar' },
          { text: 'Tabs', link: '/workspace/tabs' },
          { text: 'Workspace dashboard', link: '/workspace/dashboard' },
          { text: 'Workspace time machine', link: '/workspace/time-machine' },
          { text: 'Command palette', link: '/workspace/palette' },
        ],
      },
      {
        text: 'Working in a repository',
        items: [
          { text: 'Commit graph', link: '/repository/graph' },
          { text: 'Graph context menu', link: '/repository/graph-menu' },
          { text: 'Fetch, pull and push', link: '/repository/sync' },
          { text: 'Changes and staging', link: '/repository/changes' },
          { text: 'Writing a commit', link: '/repository/commit' },
          { text: 'Diff viewer', link: '/repository/diff' },
          { text: 'Merge conflicts', link: '/repository/conflicts' },
        ],
      },
      {
        text: 'Activity bar views',
        items: [
          { text: 'Overview', link: '/repository/views' },
          { text: 'General: metrics and health', link: '/repository/general' },
          { text: 'Commit details', link: '/repository/commit-details' },
          { text: 'Branches', link: '/repository/branches' },
          { text: 'Pull requests and CI', link: '/repository/pull-requests' },
          { text: 'Conflict radar', link: '/repository/radar' },
          { text: 'Semantic Git', link: '/repository/semantic' },
          { text: 'Stashes', link: '/repository/stashes' },
          { text: 'Tags', link: '/repository/tags' },
          { text: 'Remotes', link: '/repository/remotes' },
          { text: 'Worktrees and submodules', link: '/repository/worktrees' },
          { text: 'File history and blame', link: '/repository/file' },
          { text: 'Tools: rebase and bisect', link: '/repository/tools' },
        ],
      },
      {
        text: 'Safety',
        items: [
          { text: 'Undo and recovery', link: '/safety/undo' },
          { text: 'Confirmations and protected branches', link: '/safety/confirmations' },
          { text: 'Secret scan', link: '/safety/secrets' },
          { text: 'Simulate before you act', link: '/safety/simulate' },
          { text: 'Trusted repositories', link: '/safety/trust' },
          { text: 'Authentication', link: '/safety/authentication' },
          { text: 'Security audits', link: '/safety/audits' },
        ],
      },
      {
        text: 'The app',
        items: [
          { text: 'Integrated console', link: '/app/console' },
          { text: 'Git queue and status bar', link: '/app/queue' },
          { text: 'Settings', link: '/app/settings' },
          { text: 'AI assistant', link: '/app/ai' },
          { text: 'Plugins', link: '/guide/plugins' },
          { text: 'Keyboard shortcuts', link: '/app/shortcuts' },
          { text: 'Appearance and accessibility', link: '/app/appearance' },
          { text: 'Command line', link: '/app/cli' },
          { text: 'Privacy and files', link: '/app/privacy' },
          { text: 'Updates', link: '/app/updates' },
          { text: 'Read-only mode (without Git)', link: '/app/read-only' },
          { text: 'Troubleshooting', link: '/app/troubleshooting' },
        ],
      },
      {
        text: 'Project',
        items: [
          { text: 'Features', link: '/project/features' },
          { text: 'Changelog', link: '/project/changelog' },
          { text: 'Contributing', link: '/project/contributing' },
        ],
      },
    ],
    socialLinks: [{ icon: 'github', link: repo }],
    editLink: {
      pattern: `${repo}/edit/main/docs/site/:path`,
      text: 'Edit this page on GitHub',
    },
    search: { provider: 'local' },
    outline: { level: [2, 3] },
    footer: {
      message: 'Released under the MIT or Apache-2.0 license.',
      copyright: 'The Git Herder contributors',
    },
  },
})
