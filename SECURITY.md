# Security Policy

## Security Model

BackFox is designed around strict local privacy and credential isolation:

- **Native OS credential storage:** Personal Access Tokens are stored in macOS Keychain, Windows Credential Manager, or Linux Secret Service (D-Bus). Tokens are never persisted to `config.toml`, `state.json`, or `.git/config`.
- **Origin-scoped Git authentication:** Git credentials are supplied per-command through `GIT_CONFIG_COUNT` environment variables scoped strictly to the target host, never in command-line arguments or remote URLs.
- **Zero source uploads:** Local repository files are never uploaded to third-party services. Outbound security scanner requests (Trivy vulnerability DB updates and ScanRepo `--no-publish` checks on public GitHub/Bitbucket URLs) are enabled by default and can be disabled at any time in the Security tab for strictly offline scans.
- **Secret scrubbing:** Error messages and logs are scrubbed for bearer tokens, GitLab/GitHub PATs, and URL-embedded credentials before being stored or displayed.

## Reporting a Vulnerability

If you discover a security issue in BackFox, please do not open a public issue with exploit details. Instead, report it privately via GitHub Security Advisories on this repository so it can be verified and patched before public disclosure.
