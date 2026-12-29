# Claude account switcher: design

Status: waiting for approval. Working name: `claude-switcher`.

## Intent

The user has several Claude accounts and uses Claude Code. When the active account is close to its 5-hour or weekly limit, a background tray app switches to another account, so the running session carries on.

Known risk, told to the user: rotating accounts around usage limits may breach Anthropic's terms and could get an account suspended.

## Goals

- Runs on macOS, Windows and Linux.
- Add, remove and re-login several accounts.
- Settings: favourite account, switch threshold, auto switch on/off.
- Tray icon shows the active account; a click switches by hand.
- Auto switch in the background, without restarting Claude Code.

## Non-goals

Claude desktop app, claude.ai web, API keys, usage history, sync between machines.

## Approaches

| Approach | Trade-off |
|---|---|
| **Swap the stored login (chosen by the user)** | Sessions keep running. Depends on how Claude Code stores its login. |
| Wrapper that restarts with `--resume` | No dependence on live reload, but only covers sessions started through it. |
| One `CLAUDE_CONFIG_DIR` per account | Clean separation, but session history must be shared. |

## Tested on 2026-12-29 (macOS, Claude Code 2.1.358, headless `-p`, fake tokens, local fake API)

- Login in `.credentials.json` (Linux/Windows style): a running process used the new token on its next request.
- Login in the macOS Keychain: the old token was still used right after the swap; the new one was used 65 s later.

Not tested: the interactive terminal UI, the IDE extension, two real accounts, Windows, Linux, statusline data.

## Parts

Tauri 2 app (Rust core, small web settings window).

1. **Vault.** One record per account: the full login blob (access token, refresh token, expiry) plus the `oauthAccount` object from `~/.claude.json`. Stored in the OS secret store. Never logged.
2. **Add account.** Run `claude auth login` with a temporary `CLAUDE_CONFIG_DIR`, move the resulting login into the vault, delete the temporary copy. The current login is not touched. The first run also offers to import it.
3. **Switch.** Take Claude Code's storage and refresh locks. Check that `oauthAccount.accountUuid` matches the expected account. If it does (tokens rotate), save the active login back to that record; if not (manual `/login`), update the matching record or offer to import it. Write the target login and `oauthAccount`. Release. For 2 minutes, re-read the stored login: an old session that refreshes may write the previous account back, so identify what is there before acting.
4. **Usage.** A small statusline script writes `rate_limits.five_hour` and `seven_day` (`used_percentage`, `resets_at`) to one record per `session_id`, which the app watches. An existing statusline keeps working: the script passes input through to it.
5. **Backup signal.** A `StopFailure` hook with `rate_limit` switches if usage data was missed. The hook cannot continue the session, so the app notifies the user to type "continue", and only after the Keychain cache window (about 65 s) has passed.
6. **Tray and settings.** Active account, both percentages, account list, manual switch, settings.

## Switching rules (author's proposal)

- Switch when either window reaches 95% (adjustable).
- Target: the favourite if it has room, otherwise the next account in list order that has room.
- Once the favourite's window resets, switch back to it.
- All accounts full: stay, notify, show the earliest reset time.
- After a switch, a session's report counts only once its `rate_limits` differ from its last report before the switch: an idle session can repeat the old account's numbers much later. A report whose `resets_at` matches the previous account's window is also ignored.
- A login that fails to authenticate is marked "needs login" and skipped.

## Limits

- All Claude Code sessions on the machine share one login, so they switch together.
- Resume is fully automatic only when the switch happens before the limit. If one large turn goes from under the threshold to 100%, that session stops and the user types "continue".
- Usage is only known for the active account; others show their last seen value and reset time.
- `rate_limits` exists only for subscription accounts and after the first reply in a session.

## Left to the builder

- Check first, before building on them: statusline data in a real session and in the IDE (without it, switching before the limit fails and the design must change), `claude auth login` under a temporary config dir, real two-account swap, swapping in a login whose access token has expired, and how Claude Code's lock files work.
- Secret size limit of Windows Credential Manager.
- macOS Keychain access prompts when another app writes Claude Code's entry.
