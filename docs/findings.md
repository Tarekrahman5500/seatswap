# Task 1 findings (macOS, Claude Code 2.1.358, 2026-12-29, two real accounts in throwaway config dirs)

- Statusline: `rate_limits.five_hour` and `seven_day` with `used_percentage` and `resets_at` appear in the terminal UI. It can be absent on a session's first render. IDE extension: not checked.
- `claude auth login` with `CLAUDE_CONFIG_DIR` stores the login in keychain service `Claude Code-credentials-<first 8 hex of sha256(dir)>`; `oauthAccount` is in `<dir>/.claude.json`.
- Credentials: only `claudeAiOauth` at top level, about 700 bytes. Its keys: accessToken, refreshToken, expiresAt, refreshTokenExpiresAt, scopes, subscriptionType, subscriptionTypeSource, rateLimitTier, accountUuid, organizationUuid. No overflow or sealed files seen. Access token lasts 8 h, refresh token about 28 days.
- Real swap under a running terminal session: the next request was served by account B (checked by token hash at a local proxy), and the statusline showed B's usage.
- Expired access token: refreshed on the next request; the refresh token rotated; `accountUuid` and `oauthAccount` were unchanged.
- Locks are directories: `.oauth_refresh.lock/` (plus `.oauth_refresh.lock.owner`), `.storage-write.lock/`, `.claude.json.lock/`.
- Token owner: `claudeAiOauth.accountUuid` names the account, so comparing `oauthAccount` is not needed.

Not checked: Windows, Linux, IDE extension, keys of the default login, lock staleness rules.
