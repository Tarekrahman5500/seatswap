# SeatSwap

A tray app for people with more than one Claude subscription account who use Claude Code. When the active account is close to its 5-hour or weekly limit, it swaps Claude Code's stored login to another account. Running sessions carry on without a restart.

Not affiliated with or endorsed by Anthropic.

## Read this first

- Rotating accounts around usage limits may breach Anthropic's terms of service. Your accounts could be suspended. Use it at your own risk.
- The app reads and writes your Claude Code login. It keeps saved accounts in the OS secret store and sends them nowhere.
- Saved accounts are protected only by your OS user. On macOS they are stored through the `security` tool, as Claude Code stores its own login, so **any program running as you can read all of them** without a prompt.

## Platforms

| Platform | State |
|---|---|
| macOS (Apple silicon) | Tests pass; adding accounts, manual and automatic switching tried by hand. A real weekly limit not yet seen |
| Windows | Builds in CI, never run |
| Linux | Builds in CI, never run. Needs a Secret Service (GNOME Keyring or KWallet) and an AppIndicator-capable tray |

## Use

### First open on macOS

The app is not signed by Apple, so the first open shows **"seatswap" Not Opened**. This is expected.

1. Press **Done**.
2. Open **System Settings → Privacy & Security** and scroll to **Security**.
3. Next to the message about seatswap, press **Open Anyway** and confirm with your password or Touch ID.

This is needed once for each downloaded version.

1. Install from [Releases](https://github.com/Tarekrahman5500/seatswap/releases), or build with `npx @tauri-apps/cli@2 build` (needs Rust and Node). The builds are not signed, so your OS will warn you.
2. Open the app. Press **Import current login** to save the account you are using.
3. Press **Add account** for each other account. To sign in from another browser profile, copy the link shown. **Cancel sign-in** stops it.
4. Tick **Connect to Claude Code**. This adds a statusline and a hook to `~/.claude/settings.json`; unticking removes them.

The tray menu shows each account's usage. Click one to switch.

**Remove** takes two clicks: it turns into **Confirm**. It only forgets the saved account; it does not sign it out.

To uninstall: untick **Connect to Claude Code**, remove the accounts, quit, and delete the app.

## How it behaves

- All Claude Code sessions on a machine share one login, so they switch together.
- An account you pick by hand, even above the threshold, is kept until it is completely full.
- Usage is only known for the active account.
- Switching before the limit is seamless. If one large request jumps straight to the limit, that session stops and you type `continue`.
- On macOS a running session can use the old login for up to about a minute after a switch.
- On macOS, a very large Claude Code login (roughly over 3.5 KB, for example with many MCP server sign-ins) is written another way, and macOS may then ask for your password.
- A Claude Code lock left untouched for 60 seconds is treated as abandoned. This is an assumption about Claude Code, not something verified.
- The VS Code and JetBrains extensions have not been tried.

## Development

```bash
cargo test --manifest-path src-tauri/Cargo.toml
cd src-tauri && cargo audit
```

Tests marked `ignored` write throwaway entries to your real secret store.

## Author

Made by Tarek Rahman — [GitHub](https://github.com/Tarekrahman5500)

## Licence

MIT, see [LICENSE](LICENSE).
