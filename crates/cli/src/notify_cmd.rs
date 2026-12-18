//! `loopx notify`: post to the loop's Slack incoming webhook.

use loopx_core::outbox::{Delivery, Outbox, Outgoing, Urgency};
use loopx_core::{connectors_config, slack_report};
use serde_json::Value;
use std::process::ExitCode;

const USAGE: &str = "Usage: loopx notify [--bundle NAME] [--blocks JSON] [--urgent] [--about KEY] [--] <message text>";

/// What `loopx notify` was asked to send.
pub struct Request {
    pub bundle: Option<String>,
    pub blocks: Option<String>,
    pub urgent: bool,
    pub about: Option<String>,
    pub text: Option<String>,
}

pub fn run(req: Request) -> ExitCode {
    if held(std::env::var(slack_report::HOLD_ENV).ok().as_deref()) {
        // A batch agent: the run posts one Slack report at the end instead.
        println!("Held: this batch run posts one Slack report when it finishes.");
        return ExitCode::SUCCESS;
    }
    match send(req) {
        Ok(Delivery::Sent) => {
            println!("Sent.");
            ExitCode::SUCCESS
        }
        Ok(Delivery::Held) => {
            println!("Held for quiet hours: it goes out when they end.");
            ExitCode::SUCCESS
        }
        Ok(Delivery::Retrying(why)) => {
            println!("Not sent yet ({why}): LoopX retries it, so do not send it again.");
            ExitCode::SUCCESS
        }
        Ok(Delivery::AlreadyTold) => {
            println!("Not sent: the same alert went out in the last day.");
            ExitCode::SUCCESS
        }
        Ok(Delivery::Failed(why)) => {
            eprintln!("Slack notification failed: {why}");
            ExitCode::from(1)
        }
        Err(msg) => {
            eprintln!("{msg}");
            ExitCode::from(1)
        }
    }
}

fn send(req: Request) -> Result<Delivery, String> {
    let blocks: Option<Value> = match &req.blocks {
        Some(json) => {
            Some(serde_json::from_str(json).map_err(|e| format!("Invalid --blocks JSON: {e}"))?)
        }
        None => None,
    };
    let Some(text) = &req.text else {
        return Err(USAGE.to_string());
    };
    let urgency = if req.urgent {
        Urgency::Urgent
    } else {
        Urgency::Routine
    };
    let msg = Outgoing {
        urgency,
        ..Outgoing::slack_text(text, blocks, req.bundle.as_deref()).about(req.about.as_deref())
    };
    Ok(Outbox::real().deliver(msg, &connectors_config::live_send))
}

fn held(hold: Option<&str>) -> bool {
    hold.is_some_and(|v| !v.is_empty() && v != "0")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_batch_agent_s_messages_are_held() {
        assert!(held(Some("1")));
        assert!(!held(None));
        assert!(!held(Some("")));
        assert!(!held(Some("0")));
    }
}
