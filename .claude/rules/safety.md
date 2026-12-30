# Real logins

This app handles live OAuth tokens on the developer's own machine.

- Never read, print, change or delete the Keychain services `Claude Code-credentials`
  or `claude-switcher-vault`, or `~/.claude.json`, unless asked.
- Never log a token. Send secrets to `security` on stdin, not as arguments.
- Tests use fake values. Tests marked `ignored` write to the real secret store: run
  one by name, and only when asked.
- Changing a name in `SECRET` or `DATA` loses what users already saved.
