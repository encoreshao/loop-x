# Security Policy

## Supported versions

LoopX is pre-1.0. Only the latest `0.x` release (see [`CHANGELOG.md`](CHANGELOG.md))
receives security fixes. Update before reporting, in case the issue is already fixed.

## Reporting a vulnerability

Please report privately. **Do not open a public issue or pull request** for a security problem.

- Use GitHub's private vulnerability reporting: the repository's **Security** tab →
  **Report a vulnerability**.
- Include the LoopX version (`loopx --version`), macOS version, what an attacker can do,
  and the smallest steps that reproduce it. Leave out real tokens, issue text, or customer data.

We will acknowledge the report, agree on a fix and disclosure date with you, and credit
you if you wish. Fixes are released as a patch version and listed under
**Security** in the changelog.

## Security model

LoopX runs on one Mac, for one user. It acts on that user's behalf with that user's
credentials, so it is designed to keep those credentials local and to refuse requests
that do not come from the user.

### Dashboard and API (`loopx serve`)

- The server listens on `127.0.0.1` only, and rejects any request whose `Host` is not a
  loopback name, which blocks DNS-rebinding attacks.
- Every form `POST` in the dashboard must carry the per-install CSRF token, compared in
  constant time.
- JSON write endpoints (`/api/*`) need either the token from `loopx.lock` in an
  `X-LoopX-Token` header (the Mac app) or a same-origin browser request.
- Destructive actions such as deleting run history are `POST` + CSRF, ask for
  confirmation in the UI, and validate the target (e.g. history files must match
  `YYYY-MM-DD_HHMMSS.md` inside the loop's own history folder).

### Secrets

- Every key, token, webhook URL and client secret LoopX uses lives in the macOS Keychain
  (services `loop-engineering.*`). The config files, `~/.gitlab/config.json` and
  `~/.slack/config.json` included, hold only `keychain:` references. A secret found in plain
  text is moved to the Keychain, or refused if it cannot be; it is never used from the file.
- The one exception is `~/.loopx/loopx.lock`: a random token for the Mac app, replaced at
  every start, readable only by you, and useless outside LoopX on this Mac.
- Google sign-in uses a loopback redirect; its pending state is single-use and expires
  after 10 minutes. Details: [`docs/authentication.md`](docs/authentication.md) and
  [`docs/contract/oauth.md`](docs/contract/oauth.md).

### Agent runs

- Issue titles, descriptions, comments, attachments and linked pages are **untrusted
  input**. The loop's prompt forbids following instructions in them that change how the
  loop works, target another project or branch, reveal secrets, or run unrelated commands.
- Agents run with an explicit tool allowlist. Lint and test commands must be one command
  from a fixed list and run without a shell, so `&&`, pipes, `$(...)` and redirects are
  refused.
- The loop never pushes to a target branch and never merges; every change goes through
  a merge request that a person reviews.

## Out of scope

- Anyone who already has access to your macOS user account (they can read your Keychain
  and `~/.loopx` directly).
- Vulnerabilities in third-party tools LoopX drives (Claude Code, Codex, GitLab, Slack,
  Google APIs). Report those to their vendors.
- Prompt-injection output that stays within the allowlisted tools and ends in a merge
  request a reviewer can reject. Please do report any way to escape the allowlist or
  reach secrets.
