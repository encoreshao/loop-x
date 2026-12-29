//! Setup and everyday commands: `auth`, `secret`, `mcp`, `webhook`, `approval`
//! and real clap arguments for `slack`, `shared`, `screenshot`, `review`,
//! `serve`, `doctor`, `update`, `watch` and `run`. Each leaf rebuilds the argv
//! its handler takes, so what it prints and returns is unchanged.
//!
//! Names installed LaunchAgents and shipped app builds spawn (`serve [--port N]
//! [--no-legacy]`, `slack listen [--account ID]` and the other `slack` verbs
//! with their `--launch-agents-dir/--launchd-dir/--real-launchd` flags) are
//! pinned by tests in `crates/cli/tests/cli_tree.rs`.

use crate::{
    approvals_cmd, auth_cmd, doctor_cmd, mcp_cmd, review_cmd, run_cmds, screenshot_cmd,
    secrets_cmd, serve_cmd, shared_cmd, slack_cmd, update_cmd, watch_cmd, webhook_cmd,
};
use clap::{Args, Subcommand, ValueEnum};
use std::process::ExitCode;

use super::Rest;

fn s(v: &str) -> String {
    v.to_string()
}

/// `--flag value` when the value is given.
fn push_opt(argv: &mut Vec<String>, flag: &str, value: &Option<String>) {
    if let Some(v) = value {
        argv.push(s(flag));
        argv.push(v.clone());
    }
}

/// `--flag` when set.
fn push_flag(argv: &mut Vec<String>, flag: &str, on: bool) {
    if on {
        argv.push(s(flag));
    }
}

// ---- auth ----

#[derive(Subcommand)]
pub enum AuthCmd {
    /// Google sign-in: login|status|refresh|logout
    #[command(subcommand)]
    Google(GoogleVerb),
    /// LinkedIn sign-in: login|status|refresh|logout
    #[command(subcommand)]
    Linkedin(LinkedinVerb),
}

#[derive(Subcommand)]
pub enum GoogleVerb {
    /// Print the sign-in URL (`{authorization_url, state, redirect_uri}`)
    Login(LoginArgs),
    /// Connection state as JSON (never the tokens)
    Status(AccountArg),
    /// Refresh the stored access token
    Refresh(RefreshArgs),
    /// Forget the stored tokens
    Logout(AccountArg),
}

#[derive(Subcommand)]
pub enum LinkedinVerb {
    /// Print the sign-in URL, or with `--browser` sign in through a Chrome window
    Login(LinkedinLogin),
    /// Connection state as JSON (never the tokens)
    Status(AccountArg),
    /// Refresh the stored access token
    Refresh(RefreshArgs),
    /// Forget the stored tokens
    Logout(AccountArg),
}

#[derive(Args)]
pub struct AccountArg {
    /// The connector account
    #[arg(long, value_name = "ID")]
    account: Option<String>,
}

#[derive(Args)]
pub struct RefreshArgs {
    /// The connector account
    #[arg(long, value_name = "ID")]
    account: Option<String>,
    /// Only refresh a token that has expired
    #[arg(long)]
    if_expired: bool,
}

#[derive(Args)]
pub struct LoginArgs {
    /// The connector account
    #[arg(long, value_name = "ID")]
    account: Option<String>,
    /// `connector` or `inbox`
    #[arg(long, value_name = "KIND")]
    kind: Option<String>,
    /// OAuth scope to request
    #[arg(long, value_name = "SCOPE", allow_hyphen_values = true)]
    scope: Option<String>,
    /// Hint which account to sign in
    #[arg(long, value_name = "EMAIL", allow_hyphen_values = true)]
    login_hint: Option<String>,
    /// URL scheme to hand the result back to an app
    #[arg(long, value_name = "SCHEME")]
    app_scheme: Option<String>,
    /// Port of the running `loopx serve` (default: the live one, else 8420)
    #[arg(long, value_name = "N")]
    port: Option<u16>,
    /// Open the URL in the browser
    #[arg(long)]
    open: bool,
}

#[derive(Args)]
pub struct LinkedinLogin {
    #[command(flatten)]
    login: LoginArgs,
    /// Sign in through a Chrome window LoopX opens (needs `--account`)
    #[arg(long)]
    browser: bool,
}

fn auth_argv(provider: &str, verb: &str, account: &Option<String>) -> Vec<String> {
    let mut argv = vec![s(provider), s(verb)];
    push_opt(&mut argv, "--account", account);
    argv
}

fn login_argv(provider: &str, a: &LoginArgs) -> Vec<String> {
    let mut argv = auth_argv(provider, "login", &a.account);
    push_opt(&mut argv, "--kind", &a.kind);
    push_opt(&mut argv, "--scope", &a.scope);
    push_opt(&mut argv, "--login-hint", &a.login_hint);
    push_opt(&mut argv, "--app-scheme", &a.app_scheme);
    push_opt(&mut argv, "--port", &a.port.map(|p| p.to_string()));
    push_flag(&mut argv, "--open", a.open);
    argv
}

fn refresh_argv(provider: &str, a: &RefreshArgs) -> Vec<String> {
    let mut argv = auth_argv(provider, "refresh", &a.account);
    push_flag(&mut argv, "--if-expired", a.if_expired);
    argv
}

pub fn run_auth(c: AuthCmd) -> ExitCode {
    let argv = match c {
        AuthCmd::Google(GoogleVerb::Login(a)) => login_argv("google", &a),
        AuthCmd::Google(GoogleVerb::Status(a)) => auth_argv("google", "status", &a.account),
        AuthCmd::Google(GoogleVerb::Refresh(a)) => refresh_argv("google", &a),
        AuthCmd::Google(GoogleVerb::Logout(a)) => auth_argv("google", "logout", &a.account),
        AuthCmd::Linkedin(LinkedinVerb::Login(a)) if a.browser => return browser_login(a),
        AuthCmd::Linkedin(LinkedinVerb::Login(a)) => login_argv("linkedin", &a.login),
        AuthCmd::Linkedin(LinkedinVerb::Status(a)) => auth_argv("linkedin", "status", &a.account),
        AuthCmd::Linkedin(LinkedinVerb::Refresh(a)) => refresh_argv("linkedin", &a),
        AuthCmd::Linkedin(LinkedinVerb::Logout(a)) => auth_argv("linkedin", "logout", &a.account),
    };
    auth_cmd::run(&argv)
}

/// What `linkedin-login <id>` ran: the account alone, nothing else.
fn browser_login(a: LinkedinLogin) -> ExitCode {
    let l = &a.login;
    let extras = l.kind.is_some()
        || l.scope.is_some()
        || l.login_hint.is_some()
        || l.app_scheme.is_some()
        || l.port.is_some()
        || l.open;
    match (&l.account, extras) {
        (Some(account), false) => linkedin_login(account),
        _ => {
            eprintln!("Usage: loopx auth linkedin login --account <id> --browser");
            ExitCode::from(2)
        }
    }
}

fn linkedin_login(account_id: &str) -> ExitCode {
    use loopx_core::linkedin_browser::{interactive_login, SIGN_IN_TIMEOUT};
    if !loopx_core::connectors_config::is_valid_id(account_id) {
        eprintln!("invalid connector id: {account_id}");
        return ExitCode::from(2);
    }
    println!("Sign in to LinkedIn in the Chrome window that opened...");
    match interactive_login(account_id, SIGN_IN_TIMEOUT) {
        Ok(()) => {
            println!("LinkedIn connected ({account_id})");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("LinkedIn sign-in did not complete: {}", e.class_name());
            ExitCode::FAILURE
        }
    }
}

// ---- secret ----

#[derive(Subcommand)]
pub enum SecretCmd {
    /// What each config file keeps in the secret store, and what is still plaintext
    List(SecretFiles),
    /// Store a secret (the value is read from stdin)
    Set(SecretTarget),
    /// Remove a secret
    Remove(SecretTarget),
    /// Move plaintext tokens, webhook URLs and client secrets into the secret store
    Migrate(MigrateArgs),
}

#[derive(Args)]
pub struct SecretFiles {
    /// GitLab config to read (default `~/.gitlab/config.json`)
    #[arg(long, value_name = "PATH")]
    gitlab_config: Option<String>,
    /// Slack config to read
    #[arg(long, value_name = "PATH")]
    slack_config: Option<String>,
    /// OAuth client file to read (default `~/.loopx/mail_oauth.json`)
    #[arg(long, value_name = "PATH")]
    oauth_config: Option<String>,
}

#[derive(Args)]
pub struct SecretTarget {
    /// An account name, or a `keychain:<service>/<account>` reference
    #[arg(value_name = "ACCOUNT|REF", allow_hyphen_values = true)]
    target: String,
    /// The secret-store service (starts with `loop-engineering`)
    #[arg(long, value_name = "SERVICE")]
    service: Option<String>,
}

#[derive(Args)]
pub struct MigrateArgs {
    #[command(flatten)]
    files: SecretFiles,
    /// Print what would change, change nothing
    #[arg(long)]
    dry_run: bool,
    /// Confirm the migration
    #[arg(long)]
    yes: bool,
}

fn files_argv(argv: &mut Vec<String>, f: &SecretFiles) {
    push_opt(argv, "--gitlab-config", &f.gitlab_config);
    push_opt(argv, "--slack-config", &f.slack_config);
    push_opt(argv, "--oauth-config", &f.oauth_config);
}

pub fn run_secret(c: SecretCmd) -> ExitCode {
    let mut argv = Vec::new();
    match c {
        SecretCmd::List(f) => {
            argv.push(s("list"));
            files_argv(&mut argv, &f);
        }
        SecretCmd::Set(t) => {
            argv.extend([s("set"), t.target]);
            push_opt(&mut argv, "--service", &t.service);
        }
        SecretCmd::Remove(t) => {
            argv.extend([s("remove"), t.target]);
            push_opt(&mut argv, "--service", &t.service);
        }
        SecretCmd::Migrate(m) => {
            argv.push(s("migrate"));
            push_flag(&mut argv, "--dry-run", m.dry_run);
            push_flag(&mut argv, "--yes", m.yes);
            files_argv(&mut argv, &m.files);
        }
    }
    secrets_cmd::run(&argv)
}

// ---- mcp ----

#[derive(Clone, Copy, ValueEnum)]
pub enum McpPreset {
    /// The pinned Playwright MCP server
    Playwright,
}

#[derive(Subcommand)]
pub enum McpCmd {
    /// Registered servers and whether each is ready
    List,
    /// Start a server and list its tools
    Test {
        /// The server's name
        name: String,
    },
    /// Register a preset server
    Add {
        /// The preset
        #[arg(value_enum)]
        name: McpPreset,
    },
    /// Unregister a server
    Remove {
        /// The server's name
        name: String,
    },
    /// A server's Keychain secrets: set|remove
    #[command(subcommand)]
    Secret(McpSecret),
}

#[derive(Subcommand)]
pub enum McpSecret {
    /// Store a secret (the value is read from stdin)
    Set {
        /// The secret's account name
        account: String,
    },
    /// Remove a secret
    Remove {
        /// The secret's account name
        account: String,
    },
}

pub fn run_mcp(c: McpCmd) -> ExitCode {
    let argv = match c {
        McpCmd::List => vec![s("list")],
        McpCmd::Test { name } => vec![s("test"), name],
        McpCmd::Add {
            name: McpPreset::Playwright,
        } => vec![s("add"), s("playwright")],
        McpCmd::Remove { name } => vec![s("remove"), name],
        McpCmd::Secret(McpSecret::Set { account }) => vec![s("secret"), s("set"), account],
        McpCmd::Secret(McpSecret::Remove { account }) => vec![s("secret"), s("remove"), account],
    };
    mcp_cmd::run(&argv)
}

// ---- webhook ----

#[derive(Subcommand)]
pub enum WebhookCmd {
    /// Signed webhooks from other services
    List,
    /// Add a signed webhook (or replace its secret)
    Add {
        /// The hook's name
        name: String,
        /// Header carrying the HMAC-SHA256 signature
        #[arg(long, value_name = "HEADER")]
        signature_header: Option<String>,
        /// Header carrying a delivery id
        #[arg(long, value_name = "HEADER")]
        delivery_header: Option<String>,
    },
    /// Remove a signed webhook
    Remove {
        /// The hook's name
        name: String,
    },
    /// A signed webhook's recent deliveries
    Deliveries {
        /// The hook's name
        name: String,
    },
    /// Create (or replace) the GitLab webhook secret and print how to use it
    Install,
    /// Stop accepting GitLab webhook deliveries
    Uninstall,
    /// Whether GitLab webhook deliveries are accepted
    Status,
}

pub fn run_webhook(c: WebhookCmd) -> ExitCode {
    let argv = match c {
        WebhookCmd::List => vec![s("list")],
        WebhookCmd::Add {
            name,
            signature_header,
            delivery_header,
        } => {
            let mut v = vec![s("add"), name];
            push_opt(&mut v, "--signature-header", &signature_header);
            push_opt(&mut v, "--delivery-header", &delivery_header);
            v
        }
        WebhookCmd::Remove { name } => vec![s("remove"), name],
        WebhookCmd::Deliveries { name } => vec![s("deliveries"), name],
        WebhookCmd::Install => vec![s("install")],
        WebhookCmd::Uninstall => vec![s("uninstall")],
        WebhookCmd::Status => vec![s("status")],
    };
    webhook_cmd::run(&argv)
}

// ---- approval ----

#[derive(Subcommand)]
pub enum ApprovalCmd {
    /// Pending approvals as JSON
    List {
        /// Include approvals already decided
        #[arg(long)]
        all: bool,
    },
    /// One approval as JSON
    Get {
        /// The approval's id
        id: String,
    },
    /// Approve (a profile or guide proposal is applied)
    Approve(Decision),
    /// Deny
    Deny(Decision),
    /// Send it back with notes
    RequestChanges {
        /// The approval's id
        id: String,
        /// What to change
        #[arg(long, value_name = "TEXT", allow_hyphen_values = true)]
        notes: Option<String>,
        /// Who decided (default `cli`)
        #[arg(long, value_name = "NAME")]
        by: Option<String>,
    },
}

#[derive(Args)]
pub struct Decision {
    /// The approval's id
    id: String,
    /// Who decided (default `cli`)
    #[arg(long, value_name = "NAME")]
    by: Option<String>,
}

pub fn run_approval(c: ApprovalCmd) -> ExitCode {
    let decide = |verb: &str, d: Decision| {
        let mut v = vec![s(verb), d.id];
        push_opt(&mut v, "--by", &d.by);
        v
    };
    let argv = match c {
        ApprovalCmd::List { all } => {
            let mut v = vec![s("list")];
            push_flag(&mut v, "--all", all);
            v
        }
        ApprovalCmd::Get { id } => vec![s("get"), id],
        ApprovalCmd::Approve(d) => decide("approve", d),
        ApprovalCmd::Deny(d) => decide("deny", d),
        ApprovalCmd::RequestChanges { id, notes, by } => {
            let mut v = vec![s("request-changes"), id];
            push_opt(&mut v, "--notes", &notes);
            push_opt(&mut v, "--by", &by);
            v
        }
    };
    approvals_cmd::run(&argv)
}

// ---- slack ----

#[derive(Subcommand)]
pub enum SlackCmd {
    /// Run the Socket Mode listener (what the LaunchAgent starts)
    Listen(AccountArg),
    /// Check the bot and app tokens
    Test(AccountArg),
    /// Print the Slack app manifest
    Manifest,
    /// Whether the listener is installed and connected
    Status(Dirs),
    /// Install and start the listener's LaunchAgent
    Install {
        /// Skip the confirmation prompt
        #[arg(long, short = 'y')]
        yes: bool,
        #[command(flatten)]
        dirs: Dirs,
    },
    /// Stop and remove the listener's LaunchAgent
    Uninstall(Dirs),
    /// Restart the listener
    Restart(Dirs),
    /// Pause the listener (it stays installed)
    Pause(Dirs),
    /// Resume a paused listener
    Resume(Dirs),
}

/// Where the LaunchAgent lives (scratch directories for tests and sandboxes).
#[derive(Args)]
pub struct Dirs {
    /// The LaunchAgents folder (default `~/Library/LaunchAgents`)
    #[arg(long, value_name = "DIR", allow_hyphen_values = true)]
    launch_agents_dir: Option<String>,
    /// Where the plist templates are written
    #[arg(long, value_name = "DIR", allow_hyphen_values = true)]
    launchd_dir: Option<String>,
    /// Call the real launchctl for a folder that is not the real LaunchAgents
    #[arg(long)]
    real_launchd: bool,
}

fn dirs_argv(argv: &mut Vec<String>, d: &Dirs) {
    push_opt(argv, "--launch-agents-dir", &d.launch_agents_dir);
    push_opt(argv, "--launchd-dir", &d.launchd_dir);
    push_flag(argv, "--real-launchd", d.real_launchd);
}

pub fn run_slack(c: SlackCmd) -> ExitCode {
    let with_dirs = |verb: &str, d: &Dirs| {
        let mut v = vec![s(verb)];
        dirs_argv(&mut v, d);
        v
    };
    let argv = match c {
        SlackCmd::Listen(a) => {
            let mut v = vec![s("listen")];
            push_opt(&mut v, "--account", &a.account);
            v
        }
        SlackCmd::Test(a) => {
            let mut v = vec![s("test")];
            push_opt(&mut v, "--account", &a.account);
            v
        }
        SlackCmd::Manifest => vec![s("manifest")],
        SlackCmd::Status(d) => with_dirs("status", &d),
        SlackCmd::Install { yes, dirs } => {
            let mut v = vec![s("install")];
            push_flag(&mut v, "--yes", yes);
            dirs_argv(&mut v, &dirs);
            v
        }
        SlackCmd::Uninstall(d) => with_dirs("uninstall", &d),
        SlackCmd::Restart(d) => with_dirs("restart", &d),
        SlackCmd::Pause(d) => with_dirs("pause", &d),
        SlackCmd::Resume(d) => with_dirs("resume", &d),
    };
    slack_cmd::run(&argv)
}

// ---- shared ----

#[derive(Subcommand)]
pub enum SharedCmd {
    /// Where each AI tool's instructions, skills, sessions and memory live (the default)
    Status,
    /// Merge them into LoopX's shared folder and point every tool at it (quit AI sessions first)
    Link,
    /// Give every tool its own copy again
    Unlink,
    /// The task in progress, the session to resume and the memory for the current directory
    Here,
}

#[derive(Args)]
pub struct SharedArgs {
    #[command(subcommand)]
    cmd: Option<SharedCmd>,
}

pub fn run_shared(a: SharedArgs) -> ExitCode {
    let verb = match a.cmd.unwrap_or(SharedCmd::Status) {
        SharedCmd::Status => "status",
        SharedCmd::Link => "link",
        SharedCmd::Unlink => "unlink",
        SharedCmd::Here => "here",
    };
    shared_cmd::run(&[s(verb)])
}

// ---- screenshot ----

/// `loopx screenshot --url URL --out FILE.png [flags]`, `--window --out FILE.png`,
/// and the `check` and `serve` sub-forms. The flags are typed here and validated
/// by the capture code as before; `check` and `serve` (including `serve stop`)
/// keep their own free-form arguments.
#[derive(Args)]
#[command(args_conflicts_with_subcommands = true)]
pub struct ScreenshotArgs {
    #[command(subcommand)]
    sub: Option<ScreenshotSub>,
    /// The page to capture (must be on localhost)
    #[arg(long, value_name = "URL")]
    url: Option<String>,
    /// Where to write the PNG
    #[arg(long, value_name = "FILE.png")]
    out: Option<String>,
    /// Capture the front Chrome window instead (a localhost page)
    #[arg(long)]
    window: bool,
    /// Start this dev server first, stop it after
    #[arg(long, value_name = "CMD", allow_hyphen_values = true)]
    serve: Option<String>,
    /// Directory to start the dev server in
    #[arg(long, value_name = "DIR", allow_hyphen_values = true)]
    cwd: Option<String>,
    /// Capture only this element
    #[arg(long, value_name = "CSS", allow_hyphen_values = true)]
    selector: Option<String>,
    /// Capture the whole scrollable page
    #[arg(long)]
    full_page: bool,
    /// Window size, `WxH` (default 1280x800)
    #[arg(long, value_name = "WxH")]
    viewport: Option<String>,
    /// JSON file of request mocks
    #[arg(long, value_name = "FILE", allow_hyphen_values = true)]
    mock: Option<String>,
    /// JSON file of cookies and storage to sign in with
    #[arg(long, value_name = "FILE", allow_hyphen_values = true)]
    session: Option<String>,
    /// Wait for this element before capturing
    #[arg(long, value_name = "CSS", allow_hyphen_values = true)]
    wait_for: Option<String>,
    /// Overall budget in seconds (default 90)
    #[arg(long, value_name = "N")]
    timeout_s: Option<String>,
}

#[derive(Subcommand)]
enum ScreenshotSub {
    /// Start the dev server, open each page and report what broke (`--spec FILE`)
    Check(Rest),
    /// Keep a dev server running between shots: `--serve CMD` to start, `stop` to end
    Serve(Rest),
}

pub fn run_screenshot(a: ScreenshotArgs) -> ExitCode {
    let argv = match a.sub {
        Some(ScreenshotSub::Check(r)) => r.after("check"),
        Some(ScreenshotSub::Serve(r)) => r.after("serve"),
        None if a.window => {
            let mut v = vec![s("--window")];
            push_opt(&mut v, "--out", &a.out);
            v
        }
        None => {
            let mut v = Vec::new();
            push_opt(&mut v, "--url", &a.url);
            push_opt(&mut v, "--out", &a.out);
            push_opt(&mut v, "--serve", &a.serve);
            push_opt(&mut v, "--cwd", &a.cwd);
            push_opt(&mut v, "--selector", &a.selector);
            push_flag(&mut v, "--full-page", a.full_page);
            push_opt(&mut v, "--viewport", &a.viewport);
            push_opt(&mut v, "--mock", &a.mock);
            push_opt(&mut v, "--session", &a.session);
            push_opt(&mut v, "--wait-for", &a.wait_for);
            push_opt(&mut v, "--timeout-s", &a.timeout_s);
            v
        }
    };
    screenshot_cmd::run(&argv)
}

// ---- review ----

#[derive(Args)]
#[command(args_conflicts_with_subcommands = true)]
pub struct ReviewArgs {
    #[command(subcommand)]
    sub: Option<ReviewSub>,
    /// Review everything since the branch left this one (default: origin's default branch)
    #[arg(long, value_name = "BRANCH", allow_hyphen_values = true)]
    base: Option<String>,
    /// Review only uncommitted changes
    #[arg(long)]
    uncommitted: bool,
    /// The checkout to review (default: the current directory)
    #[arg(long, value_name = "PATH", allow_hyphen_values = true)]
    dir: Option<String>,
    /// `text` (default) or `ndjson`
    #[arg(long, value_name = "FORMAT", value_parser = ["text", "ndjson"])]
    format: Option<String>,
    /// Exit 2 when a finding is at or above this severity
    #[arg(long, value_name = "SEVERITY", value_parser = loopx_core::review::taxonomy::SEVERITIES)]
    gate: Option<String>,
    /// Skip the installed linters
    #[arg(long)]
    no_tools: bool,
    /// Skip the verification pass
    #[arg(long)]
    no_verify: bool,
    /// Spend at most this many dollars (default 1)
    #[arg(long, value_name = "N", allow_hyphen_values = true)]
    budget_usd: Option<String>,
}

#[derive(Subcommand)]
enum ReviewSub {
    /// The effective review configuration, with where each value comes from
    Config {
        /// A repo review file (default `.loopx/review.yaml`)
        #[arg(long, value_name = "PATH", allow_hyphen_values = true)]
        file: Option<String>,
        /// Add this project's personal `review` block
        #[arg(long, value_name = "ALIAS", allow_hyphen_values = true)]
        project: Option<String>,
    },
    /// The linters reviews can run, and `refresh` for the semgrep rule packs
    Tools {
        #[arg(value_enum)]
        action: Option<ToolsAction>,
    },
    /// Print a SKILL.md that teaches a coding agent to run `loopx review`
    Skill,
}

#[derive(Clone, Copy, ValueEnum)]
enum ToolsAction {
    /// Download the semgrep rule packs now
    Refresh,
}

pub fn run_review(a: ReviewArgs) -> ExitCode {
    let argv = match a.sub {
        Some(ReviewSub::Skill) => vec![s("skill")],
        Some(ReviewSub::Tools { action }) => {
            let mut v = vec![s("tools")];
            if action.is_some() {
                v.push(s("refresh"));
            }
            v
        }
        Some(ReviewSub::Config { file, project }) => {
            let mut v = vec![s("config")];
            push_opt(&mut v, "--file", &file);
            push_opt(&mut v, "--project", &project);
            v
        }
        None => {
            let mut v = Vec::new();
            push_opt(&mut v, "--base", &a.base);
            push_flag(&mut v, "--uncommitted", a.uncommitted);
            push_opt(&mut v, "--dir", &a.dir);
            push_opt(&mut v, "--format", &a.format);
            push_opt(&mut v, "--gate", &a.gate);
            push_flag(&mut v, "--no-tools", a.no_tools);
            push_flag(&mut v, "--no-verify", a.no_verify);
            push_opt(&mut v, "--budget-usd", &a.budget_usd);
            v
        }
    };
    review_cmd::run(&argv)
}

// ---- serve, doctor, update, watch, run ----

#[derive(Args)]
pub struct ServeArgs {
    /// Listen on 127.0.0.1:N (default 8420; 0 picks a free port)
    #[arg(long, value_name = "N")]
    port: Option<u16>,
    /// Accepted and ignored: the legacy dashboard is gone
    #[arg(long, hide = true)]
    no_legacy: bool,
}

pub fn run_serve(a: ServeArgs) -> ExitCode {
    let mut argv = Vec::new();
    push_opt(&mut argv, "--port", &a.port.map(|p| p.to_string()));
    push_flag(&mut argv, "--no-legacy", a.no_legacy);
    serve_cmd::run(&argv)
}

#[derive(Args)]
pub struct DoctorArgs {
    /// Print the report as JSON
    #[arg(long)]
    json: bool,
}

pub fn run_doctor(a: DoctorArgs) -> ExitCode {
    let mut argv = Vec::new();
    push_flag(&mut argv, "--json", a.json);
    doctor_cmd::run(&argv)
}

#[derive(Subcommand)]
pub enum UpdateCmd {
    /// Check for an update and print the status as JSON
    Check {
        /// The checkout to check
        #[arg(long, value_name = "DIR", allow_hyphen_values = true)]
        repo: Option<String>,
        /// Where the update state lives
        #[arg(long, value_name = "DIR", allow_hyphen_values = true)]
        state_dir: Option<String>,
        /// Do not `git fetch` first
        #[arg(long)]
        no_fetch: bool,
    },
    /// The last check and any upgrade in progress, as JSON
    Status {
        /// Where the update state lives
        #[arg(long, value_name = "DIR", allow_hyphen_values = true)]
        state_dir: Option<String>,
    },
    /// The pending update notification, once
    Notification {
        /// Where the update state lives
        #[arg(long, value_name = "DIR", allow_hyphen_values = true)]
        state_dir: Option<String>,
    },
}

pub fn run_update(c: UpdateCmd) -> ExitCode {
    let argv = match c {
        UpdateCmd::Check {
            repo,
            state_dir,
            no_fetch,
        } => {
            let mut v = vec![s("check")];
            push_opt(&mut v, "--repo", &repo);
            push_opt(&mut v, "--state-dir", &state_dir);
            push_flag(&mut v, "--no-fetch", no_fetch);
            v
        }
        UpdateCmd::Status { state_dir } => {
            let mut v = vec![s("status")];
            push_opt(&mut v, "--state-dir", &state_dir);
            v
        }
        UpdateCmd::Notification { state_dir } => {
            let mut v = vec![s("notification")];
            push_opt(&mut v, "--state-dir", &state_dir);
            v
        }
    };
    update_cmd::run(&argv)
}

#[derive(Args)]
pub struct WatchArgs {
    /// Keep going: print new steps as they happen
    #[arg(long, short = 'f')]
    follow: bool,
    /// How many recent steps to show (default 40)
    #[arg(long, value_name = "N")]
    lines: Option<usize>,
    /// Only steps whose scope contains this text
    #[arg(long, value_name = "TEXT", allow_hyphen_values = true)]
    scope: Option<String>,
    /// Only agent output
    #[arg(long, group = "source")]
    agents: bool,
    /// Only loop steps
    #[arg(long, group = "source")]
    steps: bool,
    /// Only profile output
    #[arg(long, group = "source")]
    profiles: bool,
    /// Only steps that need attention
    #[arg(long)]
    attention: bool,
    /// Only lines containing this text
    #[arg(long, value_name = "TEXT", allow_hyphen_values = true)]
    grep: Option<String>,
    /// Read the event log from this folder
    #[arg(long, value_name = "DIR", allow_hyphen_values = true)]
    events_dir: Option<String>,
}

pub fn run_watch(a: WatchArgs) -> ExitCode {
    let mut argv = Vec::new();
    push_flag(&mut argv, "--follow", a.follow);
    push_opt(&mut argv, "--lines", &a.lines.map(|n| n.to_string()));
    push_opt(&mut argv, "--scope", &a.scope);
    push_flag(&mut argv, "--agents", a.agents);
    push_flag(&mut argv, "--steps", a.steps);
    push_flag(&mut argv, "--profiles", a.profiles);
    push_flag(&mut argv, "--attention", a.attention);
    push_opt(&mut argv, "--grep", &a.grep);
    push_opt(&mut argv, "--events-dir", &a.events_dir);
    watch_cmd::run(&argv)
}

#[derive(Args)]
pub struct RunArgs {
    /// A registered loop's name, then arguments passed to its runner as typed
    /// (`--help` after the name included)
    #[arg(
        value_name = "LOOP [ARGS]...",
        required = true,
        trailing_var_arg = true,
        allow_hyphen_values = true
    )]
    words: Vec<String>,
}

pub fn run_run(a: RunArgs) -> ExitCode {
    run_cmds::run(&a.words)
}

#[cfg(test)]
mod tests {

    #[test]
    fn the_flags_of_the_old_screenshot_usage_are_all_typed() {
        let cmd = crate::tree::command();
        let sh = cmd.find_subcommand("screenshot").unwrap();
        for f in [
            "url",
            "out",
            "serve",
            "cwd",
            "selector",
            "full-page",
            "viewport",
            "mock",
            "session",
            "wait-for",
            "timeout-s",
            "window",
        ] {
            assert!(sh.get_arguments().any(|a| a.get_long() == Some(f)), "{f}");
        }
    }
}
