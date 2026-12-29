# Security policy

Please report vulnerabilities privately via GitHub Security Advisories on this repository rather than public issues.

Design rules: passwords only in a 0600 `secrets.json` in the app data dir (plain JSON, no Keychain); discovery never authenticates; all values are bound parameters; read-only connections are enforced at the session level where the engine supports it.
