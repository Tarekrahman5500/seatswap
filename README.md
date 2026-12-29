# Claude Switcher

A tray app for people with more than one Claude subscription account who use Claude Code. When the active account is close to its 5-hour or weekly limit, it swaps Claude Code's stored login to another account. Running sessions carry on without a restart.

Not affiliated with or endorsed by Anthropic.

## Read this first

- Rotating accounts around usage limits may breach Anthropic's terms of service. Your accounts could be suspended. Use it at your own risk.
- The app reads and writes your Claude Code login. It keeps saved accounts in the OS secret store and sends them nowhere.

## Platforms

| Platform | State |
|---|---|
| macOS (Apple silicon) | Builds and tests pass |
| Windows | Not run yet |
| Linux | Not run yet. Needs a Secret Service (GNOME Keyring or KWallet) and an AppIndicator-capable tray |

## Use

1. Build: `npx @tauri-apps/cli@2 build` (needs Rust and Node). The builds are not signed, so your OS will warn you.
2. Open the app. Press **Import current login** to save the account you are using.
3. Press **Add account** for each other account. To sign in from another browser profile, copy the link shown.
4. Tick **Connect to Claude Code**. This adds a statusline and a hook to `~/.claude/settings.json`; unticking removes them.

The tray menu shows each account's usage. Click one to switch.

## How it behaves

- All Claude Code sessions on a machine share one login, so they switch together.
- Usage is only known for the active account.
- Switching before the limit is seamless. If one large request jumps straight to the limit, that session stops and you type `continue`.
- On macOS a running session can use the old login for up to about a minute after a switch.

## Licence

MIT
