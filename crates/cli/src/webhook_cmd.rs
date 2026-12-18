//! `loopx webhook`: set up, check or switch off the GitLab webhook secret, and
//! manage signed webhooks from any other service (`add`, `list`, `remove`, `deliveries`).

use loopx_core::gitlab_webhook::{PATH, TOKEN_ACCOUNT, TOKEN_SERVICE};
use loopx_core::keychain::open_store;
use std::process::ExitCode;

const USAGE: &str = "Usage: loopx webhook install | status | uninstall\n       loopx webhook add <name> [--signature-header H] [--delivery-header H]\n       loopx webhook list | remove <name> | deliveries <name>";

pub fn run(args: &[String]) -> ExitCode {
    if let Some(code) = signed(args) {
        return code;
    }
    let store = match open_store(TOKEN_SERVICE) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("cannot open the secret store: {e}");
            return ExitCode::from(1);
        }
    };
    match args.first().map(String::as_str) {
        Some("install") => {
            let token = loopx_core::sha256::hex(&loopx_core::sha256::random_bytes(24));
            if let Err(e) = store.set(TOKEN_ACCOUNT, &token) {
                eprintln!("cannot save the token: {e}");
                return ExitCode::from(1);
            }
            println!(
                "GitLab webhook ready.\n\n\
1. LoopX listens on 127.0.0.1 only, so expose it with a tunnel you run, e.g.\n   cloudflared tunnel --url http://127.0.0.1:8420\n   (only {PATH} answers requests from outside; every other page refuses them).\n\
2. In each GitLab project: Settings > Webhooks > Add new webhook\n   URL:          <your tunnel URL>{PATH}\n   Secret token: {token}\n   Triggers:     Comments, Issues events, Merge request events, Pipeline events\n\n\
A comment on, or assignment of, an issue then queues that issue within a minute;\na failed pipeline queues the Pipeline Doctor; a push to a merge request you are\nassigned to or reviewing queues the MR Review loop, and a comment whose first line\nis `loopx review`, `loopx pause`, `loopx resume` or `loopx fix` is applied by it. Run `loopx webhook install` again to\nreplace the token, `loopx webhook uninstall` to stop accepting deliveries."
            );
            ExitCode::SUCCESS
        }
        Some("status") => {
            match store.get(TOKEN_ACCOUNT) {
                Ok(Some(t)) if !t.is_empty() => {
                    println!("On: deliveries to {PATH} with the saved secret token are accepted.")
                }
                _ => println!("Off: run `loopx webhook install` to accept GitLab webhooks."),
            }
            ExitCode::SUCCESS
        }
        Some("uninstall") => match store.delete(TOKEN_ACCOUNT) {
            Ok(()) => {
                println!("Off: GitLab webhook deliveries are refused.");
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("cannot remove the token: {e}");
                ExitCode::from(1)
            }
        },
        _ => {
            eprintln!("{USAGE}");
            ExitCode::from(2)
        }
    }
}

fn flag<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .map(String::as_str)
}

/// The signed-webhook subcommands; `None` for the GitLab ones.
fn signed(args: &[String]) -> Option<ExitCode> {
    use loopx_core::webhooks as hooks;
    let verb = args.first().map(String::as_str)?;
    if !matches!(verb, "add" | "list" | "remove" | "deliveries") {
        return None;
    }
    let home = loopx_core::config::home_dir();
    let store = match open_store(hooks::SECRET_SERVICE) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("cannot open the secret store: {e}");
            return Some(ExitCode::from(1));
        }
    };
    let name = args
        .get(1)
        .map(String::as_str)
        .filter(|n| !n.starts_with("--"));
    let fail = |e: String| {
        eprintln!("{e}");
        Some(ExitCode::from(1))
    };
    match (verb, name) {
        ("add", Some(name)) => {
            let signature =
                flag(args, "--signature-header").unwrap_or(hooks::DEFAULT_SIGNATURE_HEADER);
            let delivery = flag(args, "--delivery-header");
            let now = chrono::Utc::now().to_rfc3339();
            match hooks::add(&home, store.as_ref(), name, signature, delivery, &now) {
                Ok(secret) => {
                    println!(
                        "Webhook {name} ready.\n\n\
1. LoopX listens on 127.0.0.1 only, so expose it with a tunnel you run, e.g.\n   cloudflared tunnel --url http://127.0.0.1:8420\n\
2. In the sending service, add a webhook:\n   URL:     <your tunnel URL>{}{name}\n   Secret:  {secret}\n   It must sign the body with HMAC-SHA256 in the {signature} header\n   (the hex digest, optionally prefixed with sha256=).\n\
3. In a loop's loop.yaml:\n   trigger: {{type: event, on: {}, where: {{hook: {name}}}}}\n\n\
Each delivery becomes one event with the sender's payload, which the loop must treat as untrusted.\nRun `loopx webhook add {name}` again to replace the secret.",
                        hooks::PATH_PREFIX,
                        hooks::EVENT_TYPE,
                    );
                    Some(ExitCode::SUCCESS)
                }
                Err(e) => fail(e),
            }
        }
        ("remove", Some(name)) => match hooks::remove(&home, store.as_ref(), name) {
            Ok(()) => {
                println!("Removed webhook {name}; its deliveries are refused.");
                Some(ExitCode::SUCCESS)
            }
            Err(e) => fail(e),
        },
        ("list", None) => {
            let all = hooks::list(&home);
            if all.is_empty() {
                println!("No signed webhooks. Add one with `loopx webhook add <name>`.");
            }
            for h in all {
                let last = hooks::deliveries(&home, &h.name).pop();
                let last = last
                    .map(|d| {
                        format!(
                            "last: {} {}",
                            d["at"].as_str().unwrap_or(""),
                            d["outcome"].as_str().unwrap_or("")
                        )
                    })
                    .unwrap_or_else(|| "no deliveries yet".into());
                println!("{}  {}{}  ({last})", h.name, hooks::PATH_PREFIX, h.name);
            }
            Some(ExitCode::SUCCESS)
        }
        ("deliveries", Some(name)) => {
            if hooks::find(&home, name).is_none() {
                return fail(format!("no hook named {name:?}"));
            }
            for d in hooks::deliveries(&home, name) {
                println!(
                    "{}  {:<14} {}",
                    d["at"].as_str().unwrap_or(""),
                    d["outcome"].as_str().unwrap_or(""),
                    d["delivery"].as_str().unwrap_or("")
                );
            }
            Some(ExitCode::SUCCESS)
        }
        _ => {
            eprintln!("{USAGE}");
            Some(ExitCode::from(2))
        }
    }
}
