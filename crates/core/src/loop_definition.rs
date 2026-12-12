//! `loop.yaml` parsing and validation. Mirrors `bin/loop_definition.py`.
//!
//! YAML crate: `serde_norway`, the maintained fork of the (archived)
//! `serde_yaml`. `serde_yml` is deprecated/unsound and `yaml-rust2` has no serde
//! layer. Python's `yaml.safe_load` produces plain dict/list/scalars, which is
//! exactly what parsing into [`serde_json::Value`] gives, so the validation
//! below is a line-for-line port of `LoopDefinition.from_dict` working on that
//! dynamic value. Known difference: an explicit `null` for a stop-condition or
//! retry field falls back to its default instead of being stored as `None`.

use serde::Serialize;
use serde_json::Value;
use std::path::Path;

pub const DEFAULT_MAX_ITERATIONS: i64 = 3;
pub const DEFAULT_MAX_RUNTIME_MINUTES: f64 = 30.0;
pub const DEFAULT_MAX_COST_USD: f64 = 5.0;
pub const DEFAULT_NO_PROGRESS_ITERATIONS: i64 = 2;
pub const DEFAULT_MR_REVIEW_WAKES: i64 = 10;
pub const DEFAULT_MR_READ_FAILURES: i64 = 8;
pub const VERIFICATION_MODES: [&str; 2] = ["observe", "gate"];

#[derive(Debug, thiserror::Error)]
pub enum DefinitionError {
    /// Same texts as the Python `ValueError`s.
    #[error("{0}")]
    Invalid(String),
    #[error("cannot read {0}: {1}")]
    Io(String, std::io::Error),
    #[error("{0}: invalid YAML: {1}")]
    Yaml(String, String),
}

fn invalid<T>(msg: impl Into<String>) -> Result<T, DefinitionError> {
    Err(DefinitionError::Invalid(msg.into()))
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TriggerConfig {
    #[serde(rename = "type")]
    pub kind: String,
    pub schedule: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub on: Option<String>,
    #[serde(rename = "where", skip_serializing_if = "serde_json::Map::is_empty")]
    pub filter: serde_json::Map<String, Value>,
}

fn is_scalar(v: &Value) -> bool {
    !matches!(v, Value::Array(_) | Value::Object(_))
}

fn parse_trigger(trigger: &Value) -> Result<TriggerConfig, DefinitionError> {
    let kind = required_str(trigger, "type", "trigger.type")?;
    let schedule = opt_string(Some(trigger), "schedule", "trigger.schedule")?;
    let on = opt_string(Some(trigger), "on", "trigger.on")?;
    let filter = match get(Some(trigger), "where") {
        None => serde_json::Map::new(),
        Some(Value::Object(map)) => {
            for (key, value) in map {
                let ok = match value {
                    Value::Array(items) => items.iter().all(is_scalar),
                    other => is_scalar(other),
                };
                if !ok {
                    return invalid(format!(
                        "LoopDefinition: 'trigger.where.{key}' must be a scalar or a list of scalars"
                    ));
                }
            }
            map.clone()
        }
        Some(_) => return invalid("LoopDefinition: 'trigger.where' must be a mapping"),
    };
    if kind == "event" && on.as_deref().is_none_or(|s| s.trim().is_empty()) {
        return invalid("LoopDefinition: an event trigger needs a non-empty 'trigger.on'");
    }
    Ok(TriggerConfig {
        kind,
        schedule,
        on,
        filter,
    })
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct GoalConfig {
    #[serde(rename = "type")]
    pub kind: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct AgentConfig {
    pub provider: Option<String>,
    pub model: Option<String>,
    pub models: PhaseModels,
    #[serde(skip_serializing_if = "IssuePhases::is_unset")]
    pub phases: IssuePhases,
}

/// A gated issue fix split into separate sessions: a planner, a coder
/// working test-first, and a tester; the `agent_review` verifier reviews.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct IssuePhases {
    pub enabled: bool,
    pub planner: Option<String>,
    pub coder: Option<String>,
    pub tester: Option<String>,
    /// A linked issue's repositories are coded at the same time when none
    /// waits on another, up to the parallel-issue limit.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub parallel_repos: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IssueRole {
    Planner,
    Coder,
    Tester,
}

impl IssuePhases {
    fn is_unset(&self) -> bool {
        *self == Self::default()
    }

    /// The model for `role`; `"default"` and empty mean "no flag".
    pub fn model_for(&self, role: IssueRole) -> Option<&str> {
        match role {
            IssueRole::Planner => &self.planner,
            IssueRole::Coder => &self.coder,
            IssueRole::Tester => &self.tester,
        }
        .as_deref()
        .map(str::trim)
        .filter(|m| !m.is_empty() && *m != "default")
    }
}

/// Per-phase model overrides for the MR-feedback path (plan/execute/validate).
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct PhaseModels {
    pub plan: Option<String>,
    pub execute: Option<String>,
    pub validate: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Plan,
    Execute,
    Validate,
}

impl AgentConfig {
    /// The model for `phase`: its own entry, else `model`; `"default"` and
    /// empty mean "no flag".
    pub fn model_for(&self, phase: Phase) -> Option<&str> {
        let own = match phase {
            Phase::Plan => &self.models.plan,
            Phase::Execute => &self.models.execute,
            Phase::Validate => &self.models.validate,
        };
        own.as_deref()
            .or(self.model.as_deref())
            .map(str::trim)
            .filter(|m| !m.is_empty() && *m != "default")
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct ContextConfig {
    pub sources: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct VerificationConfig {
    pub required: Vec<String>,
    /// `"observe"` or `"gate"`.
    pub mode: String,
}

impl Default for VerificationConfig {
    fn default() -> Self {
        Self {
            required: Vec::new(),
            mode: "observe".into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct StopConditions {
    pub max_iterations: i64,
    pub max_runtime_minutes: f64,
    pub max_cost_usd: f64,
    pub no_progress_iterations: i64,
    /// Review rounds on one merge request before its watch stops.
    pub mr_review_wakes: i64,
    /// Failed reads of one merge request in a row before its watch stops.
    pub mr_read_failures: i64,
}

impl Default for StopConditions {
    fn default() -> Self {
        Self {
            max_iterations: DEFAULT_MAX_ITERATIONS,
            max_runtime_minutes: DEFAULT_MAX_RUNTIME_MINUTES,
            max_cost_usd: DEFAULT_MAX_COST_USD,
            no_progress_iterations: DEFAULT_NO_PROGRESS_ITERATIONS,
            mr_review_wakes: DEFAULT_MR_REVIEW_WAKES,
            mr_read_failures: DEFAULT_MR_READ_FAILURES,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RetryConfig {
    pub enabled: bool,
    pub max_attempts: i64,
}

impl Default for RetryConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            max_attempts: 2,
        }
    }
}

/// Budget for the setup-doctor pass, on top of `stop_conditions`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SetupDoctorConfig {
    pub enabled: bool,
    pub max_attempts: i64,
    pub max_runtime_minutes: f64,
    pub max_cost_usd: f64,
}

impl Default for SetupDoctorConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            max_attempts: 3,
            max_runtime_minutes: 25.0,
            max_cost_usd: 2.0,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct PermissionsConfig {
    pub credentials_read: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LoopDefinition {
    pub name: String,
    pub version: i64,
    pub trigger: TriggerConfig,
    pub goal: GoalConfig,
    pub agent: AgentConfig,
    pub context: ContextConfig,
    pub actions: Vec<String>,
    pub verification: VerificationConfig,
    pub stop_conditions: StopConditions,
    pub human_gates: Vec<String>,
    pub retry: RetryConfig,
    pub setup_doctor: SetupDoctorConfig,
    /// Raw verifier specs, resolved by `loop_verifiers::build_verifiers`.
    pub verifiers: Vec<Value>,
    pub permissions: PermissionsConfig,
    pub observability_enabled: bool,
    /// Names in the per-machine MCP registry (`mcp_registry`).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub mcp_servers: Vec<String>,
}

fn section<'a>(data: &'a Value, key: &str) -> Result<Option<&'a Value>, DefinitionError> {
    match data.get(key) {
        None => Ok(None),
        Some(v) if v.is_object() => Ok(Some(v)),
        Some(_) => invalid(format!("LoopDefinition: '{key}' must be a mapping")),
    }
}

fn get<'a>(sec: Option<&'a Value>, key: &str) -> Option<&'a Value> {
    sec.and_then(|s| s.get(key)).filter(|v| !v.is_null())
}

fn string_list(
    sec: Option<&Value>,
    key: &str,
    label: &str,
) -> Result<Vec<String>, DefinitionError> {
    match get(sec, key) {
        None => Ok(Vec::new()),
        Some(Value::Array(items)) => items
            .iter()
            .map(|i| match i {
                Value::String(s) => Ok(s.clone()),
                _ => invalid(format!(
                    "LoopDefinition: '{label}' must be a list of strings"
                )),
            })
            .collect(),
        Some(_) => invalid(format!(
            "LoopDefinition: '{label}' must be a list of strings"
        )),
    }
}

fn opt_string(
    sec: Option<&Value>,
    key: &str,
    label: &str,
) -> Result<Option<String>, DefinitionError> {
    match get(sec, key) {
        None => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(_) => invalid(format!("LoopDefinition: '{label}' must be a string")),
    }
}

fn int_or(
    sec: Option<&Value>,
    key: &str,
    label: &str,
    default: i64,
) -> Result<i64, DefinitionError> {
    match get(sec, key) {
        None => Ok(default),
        Some(v) => v
            .as_i64()
            .or_else(|| v.as_f64().filter(|f| f.fract() == 0.0).map(|f| f as i64))
            .map_or_else(
                || invalid(format!("LoopDefinition: '{label}' must be a number")),
                Ok,
            ),
    }
}

fn float_or(
    sec: Option<&Value>,
    key: &str,
    label: &str,
    default: f64,
) -> Result<f64, DefinitionError> {
    match get(sec, key) {
        None => Ok(default),
        Some(v) => v.as_f64().map_or_else(
            || invalid(format!("LoopDefinition: '{label}' must be a number")),
            Ok,
        ),
    }
}

fn bool_or(
    sec: Option<&Value>,
    key: &str,
    label: &str,
    default: bool,
) -> Result<bool, DefinitionError> {
    match get(sec, key) {
        None => Ok(default),
        Some(Value::Bool(b)) => Ok(*b),
        Some(_) => invalid(format!("LoopDefinition: '{label}' must be a boolean")),
    }
}

fn required_str(sec: &Value, key: &str, label: &str) -> Result<String, DefinitionError> {
    match sec.get(key) {
        None => invalid(format!("LoopDefinition: missing required field '{label}'")),
        Some(Value::String(s)) => Ok(s.clone()),
        Some(_) => invalid(format!("LoopDefinition: '{label}' must be a string")),
    }
}

fn parse_phase_models(agent: Option<&Value>) -> Result<PhaseModels, DefinitionError> {
    let Some(v) = get(agent, "models") else {
        return Ok(PhaseModels::default());
    };
    let Some(map) = v.as_object() else {
        return invalid("LoopDefinition: 'agent.models' must be a mapping");
    };
    for key in map.keys() {
        if !["plan", "execute", "validate"].contains(&key.as_str()) {
            return invalid(format!(
                "LoopDefinition: unknown key 'agent.models.{key}' (expected plan, execute, validate)"
            ));
        }
    }
    Ok(PhaseModels {
        plan: opt_string(Some(v), "plan", "agent.models.plan")?,
        execute: opt_string(Some(v), "execute", "agent.models.execute")?,
        validate: opt_string(Some(v), "validate", "agent.models.validate")?,
    })
}

fn parse_issue_phases(agent: Option<&Value>) -> Result<IssuePhases, DefinitionError> {
    let Some(v) = get(agent, "phases") else {
        return Ok(IssuePhases::default());
    };
    let Some(map) = v.as_object() else {
        return invalid("LoopDefinition: 'agent.phases' must be a mapping");
    };
    for key in map.keys() {
        if !["enabled", "planner", "coder", "tester", "parallel_repos"].contains(&key.as_str()) {
            return invalid(format!(
                "LoopDefinition: unknown key 'agent.phases.{key}' (expected enabled, planner, coder, tester, parallel_repos)"
            ));
        }
    }
    Ok(IssuePhases {
        enabled: bool_or(Some(v), "enabled", "agent.phases.enabled", false)?,
        planner: opt_string(Some(v), "planner", "agent.phases.planner")?,
        coder: opt_string(Some(v), "coder", "agent.phases.coder")?,
        tester: opt_string(Some(v), "tester", "agent.phases.tester")?,
        parallel_repos: bool_or(
            Some(v),
            "parallel_repos",
            "agent.phases.parallel_repos",
            false,
        )?,
    })
}

fn parse_mcp_servers(data: &Value) -> Result<Vec<String>, DefinitionError> {
    let names = string_list(Some(data), "mcp_servers", "mcp_servers")?;
    for (i, n) in names.iter().enumerate() {
        if !crate::mcp_registry::valid_name(n) {
            return invalid(format!(
                "LoopDefinition: 'mcp_servers[{i}]' must be lowercase letters, digits and -, got '{n}'"
            ));
        }
        if names[..i].contains(n) {
            return invalid(format!("LoopDefinition: 'mcp_servers[{i}]' repeats '{n}'"));
        }
    }
    Ok(names)
}

impl LoopDefinition {
    /// `LoopDefinition.from_dict`: validate a parsed mapping.
    pub fn from_value(data: &Value) -> Result<Self, DefinitionError> {
        if !data.is_object() {
            return invalid("LoopDefinition: top level must be a mapping");
        }
        for required in ["name", "version", "trigger", "goal"] {
            if data.get(required).is_none() {
                return invalid(format!(
                    "LoopDefinition: missing required field '{required}'"
                ));
            }
        }
        let trigger = section(data, "trigger")?.expect("checked present");
        if trigger.get("type").is_none() {
            return invalid("LoopDefinition: missing required field 'trigger.type'");
        }
        let goal = section(data, "goal")?.expect("checked present");
        if goal.get("type").is_none() {
            return invalid("LoopDefinition: missing required field 'goal.type'");
        }
        let agent = section(data, "agent")?;
        let context = section(data, "context")?;
        let verification = section(data, "verification")?;
        let stop = section(data, "stop_conditions")?;
        let retry = section(data, "retry")?;
        let setup_doctor = section(data, "setup_doctor")?;
        let permissions = section(data, "permissions")?;

        let mode = match get(verification, "mode") {
            None => "observe".to_string(),
            Some(Value::String(s)) => s.clone(),
            Some(other) => other.to_string(),
        };
        if !VERIFICATION_MODES.contains(&mode.as_str()) {
            return invalid(format!(
                "LoopDefinition: verification.mode must be one of ['gate', 'observe'], got '{mode}'"
            ));
        }

        let version = match data.get("version") {
            Some(v) => v.as_i64().map_or_else(
                || invalid("LoopDefinition: 'version' must be an integer"),
                Ok,
            )?,
            None => unreachable!("checked present"),
        };
        let stop_defaults = StopConditions::default();
        let retry_defaults = RetryConfig::default();
        let doctor_defaults = SetupDoctorConfig::default();
        Ok(LoopDefinition {
            name: required_str(data, "name", "name")?,
            version,
            trigger: parse_trigger(trigger)?,
            goal: GoalConfig {
                kind: required_str(goal, "type", "goal.type")?,
            },
            agent: AgentConfig {
                provider: opt_string(agent, "provider", "agent.provider")?,
                model: opt_string(agent, "model", "agent.model")?,
                models: parse_phase_models(agent)?,
                phases: parse_issue_phases(agent)?,
            },
            context: ContextConfig {
                sources: string_list(context, "sources", "context.sources")?,
            },
            actions: string_list(Some(data), "actions", "actions")?,
            verification: VerificationConfig {
                required: string_list(verification, "required", "verification.required")?,
                mode,
            },
            stop_conditions: StopConditions {
                max_iterations: int_or(
                    stop,
                    "max_iterations",
                    "stop_conditions.max_iterations",
                    stop_defaults.max_iterations,
                )?,
                max_runtime_minutes: float_or(
                    stop,
                    "max_runtime_minutes",
                    "stop_conditions.max_runtime_minutes",
                    stop_defaults.max_runtime_minutes,
                )?,
                max_cost_usd: float_or(
                    stop,
                    "max_cost_usd",
                    "stop_conditions.max_cost_usd",
                    stop_defaults.max_cost_usd,
                )?,
                no_progress_iterations: int_or(
                    stop,
                    "no_progress_iterations",
                    "stop_conditions.no_progress_iterations",
                    stop_defaults.no_progress_iterations,
                )?,
                mr_review_wakes: int_or(
                    stop,
                    "mr_review_wakes",
                    "stop_conditions.mr_review_wakes",
                    stop_defaults.mr_review_wakes,
                )?,
                mr_read_failures: int_or(
                    stop,
                    "mr_read_failures",
                    "stop_conditions.mr_read_failures",
                    stop_defaults.mr_read_failures,
                )?,
            },
            human_gates: string_list(Some(data), "human_gates", "human_gates")?,
            retry: RetryConfig {
                enabled: bool_or(retry, "enabled", "retry.enabled", retry_defaults.enabled)?,
                max_attempts: int_or(
                    retry,
                    "max_attempts",
                    "retry.max_attempts",
                    retry_defaults.max_attempts,
                )?,
            },
            setup_doctor: SetupDoctorConfig {
                enabled: bool_or(
                    setup_doctor,
                    "enabled",
                    "setup_doctor.enabled",
                    doctor_defaults.enabled,
                )?,
                max_attempts: int_or(
                    setup_doctor,
                    "max_attempts",
                    "setup_doctor.max_attempts",
                    doctor_defaults.max_attempts,
                )?,
                max_runtime_minutes: float_or(
                    setup_doctor,
                    "max_runtime_minutes",
                    "setup_doctor.max_runtime_minutes",
                    doctor_defaults.max_runtime_minutes,
                )?,
                max_cost_usd: float_or(
                    setup_doctor,
                    "max_cost_usd",
                    "setup_doctor.max_cost_usd",
                    doctor_defaults.max_cost_usd,
                )?,
            },
            verifiers: match data.get("verifiers") {
                None | Some(Value::Null) => Vec::new(),
                Some(Value::Array(items)) => items.clone(),
                Some(_) => return invalid("LoopDefinition: 'verifiers' must be a list"),
            },
            permissions: PermissionsConfig {
                credentials_read: bool_or(
                    permissions,
                    "credentials_read",
                    "permissions.credentials_read",
                    false,
                )?,
            },
            observability_enabled: bool_or(
                Some(data),
                "observability_enabled",
                "observability_enabled",
                true,
            )?,
            mcp_servers: parse_mcp_servers(data)?,
        })
    }

    /// Parse YAML text; `origin` names the source in error messages.
    pub fn from_yaml_str(text: &str, origin: &str) -> Result<Self, DefinitionError> {
        let value: Value = serde_norway::from_str(text)
            .map_err(|e| DefinitionError::Yaml(origin.to_string(), e.to_string()))?;
        Self::from_value(&value)
    }

    /// `LoopDefinition.from_yaml(path)`.
    pub fn from_yaml(path: &Path) -> Result<Self, DefinitionError> {
        let text = std::fs::read_to_string(path)
            .map_err(|e| DefinitionError::Io(path.display().to_string(), e))?;
        Self::from_yaml_str(&text, &path.display().to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn example() -> Value {
        json!({
            "name": "gitlab-issue-fixer",
            "version": 1,
            "trigger": {"type": "schedule", "schedule": "0 10 * * 1-5"},
            "goal": {"type": "issue_resolution"},
            "agent": {"provider": "claude", "model": "default"},
            "context": {"sources": ["issue", "repository", "project_memory", "task_memory"]},
            "actions": ["inspect_issue", "inspect_repository", "modify_code", "run_tests", "create_merge_request"],
            "verification": {"required": ["tests", "lint", "diff_scope"]},
            "stop_conditions": {"max_iterations": 3, "max_runtime_minutes": 30, "max_cost_usd": 5, "no_progress_iterations": 2},
            "human_gates": ["merge", "production_deploy"],
            "retry": {"enabled": true, "max_attempts": 2},
        })
    }

    fn minimal() -> Value {
        json!({"name": "minimal-loop", "version": 1, "trigger": {"type": "manual"}, "goal": {"type": "issue_resolution"}})
    }

    fn err(v: &Value) -> String {
        LoopDefinition::from_value(v).unwrap_err().to_string()
    }

    fn with_agent(agent: Value) -> Value {
        let mut v = minimal();
        v["agent"] = agent;
        v
    }

    #[test]
    fn mcp_servers_parses_and_defaults_empty() {
        assert!(LoopDefinition::from_value(&minimal())
            .unwrap()
            .mcp_servers
            .is_empty());
        let mut v = minimal();
        v["mcp_servers"] = json!(["playwright", "sentry-2"]);
        let d = LoopDefinition::from_value(&v).unwrap();
        assert_eq!(d.mcp_servers, vec!["playwright", "sentry-2"]);
        assert_eq!(
            serde_json::to_value(&d).unwrap()["mcp_servers"],
            json!(["playwright", "sentry-2"])
        );
    }

    #[test]
    fn bad_or_duplicate_mcp_server_names_are_invalid() {
        for (list, want) in [
            (json!(["ok", "Bad_Name"]), "mcp_servers[1]"),
            (json!(["playwright", "playwright"]), "mcp_servers[1]"),
            (json!("playwright"), "mcp_servers"),
            (json!([1]), "mcp_servers"),
        ] {
            let mut v = minimal();
            v["mcp_servers"] = list;
            let e = err(&v);
            assert!(e.contains(want), "{e}");
        }
    }

    #[test]
    fn existing_definitions_serialize_unchanged() {
        for v in [minimal(), example()] {
            let d = LoopDefinition::from_value(&v).unwrap();
            let out = serde_json::to_value(&d).unwrap();
            assert!(out.get("mcp_servers").is_none(), "{out}");
        }
    }

    #[test]
    fn agent_models_parse_and_fall_back() {
        let d = LoopDefinition::from_value(&with_agent(json!({
            "model": "default",
            "models": {"plan": "opus", "execute": "sonnet", "validate": "opus"}
        })))
        .unwrap();
        assert_eq!(d.agent.model_for(Phase::Plan), Some("opus"));
        assert_eq!(d.agent.model_for(Phase::Execute), Some("sonnet"));
        assert_eq!(d.agent.model_for(Phase::Validate), Some("opus"));
        let d = LoopDefinition::from_value(&with_agent(json!({"model": "sonnet"}))).unwrap();
        for p in [Phase::Plan, Phase::Execute, Phase::Validate] {
            assert_eq!(d.agent.model_for(p), Some("sonnet"));
        }
        let d = LoopDefinition::from_value(&with_agent(json!({"model": "default"}))).unwrap();
        assert_eq!(d.agent.model_for(Phase::Plan), None);
        let d = LoopDefinition::from_value(&with_agent(json!({"models": {"plan": ""}}))).unwrap();
        assert_eq!(d.agent.model_for(Phase::Plan), None);
        assert!(err(&with_agent(json!({"models": {"bogus": "x"}}))).contains("agent.models.bogus"));
    }

    #[test]
    fn issue_phases_parse_and_stay_out_of_the_serialized_form_when_absent() {
        let d = LoopDefinition::from_value(&with_agent(json!({
            "model": "opus",
            "phases": {"enabled": true, "planner": "opus", "coder": "sonnet", "tester": " default "}
        })))
        .unwrap();
        assert!(d.agent.phases.enabled);
        assert_eq!(d.agent.phases.model_for(IssueRole::Planner), Some("opus"));
        assert_eq!(d.agent.phases.model_for(IssueRole::Coder), Some("sonnet"));
        assert_eq!(d.agent.phases.model_for(IssueRole::Tester), None);
        let out = serde_json::to_value(&d).unwrap();
        assert_eq!(out["agent"]["phases"]["coder"], "sonnet");

        let d = LoopDefinition::from_value(&with_agent(json!({"model": "opus"}))).unwrap();
        assert!(!d.agent.phases.enabled);
        let out = serde_json::to_value(&d).unwrap();
        assert!(out["agent"].get("phases").is_none(), "{out}");

        assert!(err(&with_agent(json!({"phases": {"reviewer": "opus"}})))
            .contains("agent.phases.reviewer"));
        assert!(err(&with_agent(json!({"phases": {"enabled": "yes"}})))
            .contains("agent.phases.enabled"));
    }

    #[test]
    fn parallel_repos_is_opt_in_and_unserialized_when_off() {
        let d =
            LoopDefinition::from_value(&with_agent(json!({"phases": {"enabled": true}}))).unwrap();
        assert!(!d.agent.phases.parallel_repos);
        let out = serde_json::to_value(&d).unwrap();
        assert!(
            out["agent"]["phases"].get("parallel_repos").is_none(),
            "{out}"
        );
        let d = LoopDefinition::from_value(&with_agent(json!({
            "phases": {"enabled": true, "parallel_repos": true}
        })))
        .unwrap();
        assert!(d.agent.phases.parallel_repos);
        assert!(
            err(&with_agent(json!({"phases": {"parallel_repos": "yes"}})))
                .contains("agent.phases.parallel_repos")
        );
    }

    #[test]
    fn event_trigger_parses_on_and_where() {
        let mut v = minimal();
        v["trigger"] = json!({
            "type": "event",
            "on": "pipeline_doctor.diagnosed",
            "where": {"mr_owned_by_loop": true, "category": ["test_failure", "lint"]},
        });
        let d = LoopDefinition::from_value(&v).unwrap();
        assert_eq!(d.trigger.kind, "event");
        assert_eq!(d.trigger.on.as_deref(), Some("pipeline_doctor.diagnosed"));
        assert_eq!(d.trigger.filter["mr_owned_by_loop"], json!(true));
        assert_eq!(
            d.trigger.filter["category"],
            json!(["test_failure", "lint"])
        );
        let out = serde_json::to_value(&d.trigger).unwrap();
        assert_eq!(out["on"], v["trigger"]["on"]);
        assert_eq!(out["where"], v["trigger"]["where"]);
        v["trigger"] = json!({"type": "event", "on": "x.y"});
        assert!(LoopDefinition::from_value(&v)
            .unwrap()
            .trigger
            .filter
            .is_empty());
    }

    #[test]
    fn event_trigger_without_on_is_invalid() {
        for trigger in [
            json!({"type": "event"}),
            json!({"type": "event", "on": ""}),
            json!({"type": "event", "on": 3}),
        ] {
            let mut v = minimal();
            v["trigger"] = trigger;
            assert!(err(&v).contains("trigger.on"), "{}", err(&v));
        }
    }

    #[test]
    fn where_rejects_nested_objects() {
        for (key, bad) in [
            ("nested", json!({"a": 1})),
            ("list_of_objects", json!([{"a": 1}])),
            ("list_of_lists", json!([[1]])),
        ] {
            let mut v = minimal();
            v["trigger"] = json!({"type": "event", "on": "x", "where": {key: bad}});
            assert!(
                err(&v).contains(&format!("trigger.where.{key}")),
                "{}",
                err(&v)
            );
        }
        let mut v = minimal();
        v["trigger"] = json!({"type": "event", "on": "x", "where": ["a"]});
        assert!(err(&v).contains("trigger.where"));
    }

    #[test]
    fn schedule_trigger_is_unchanged() {
        let d = LoopDefinition::from_value(&example()).unwrap();
        assert_eq!(d.trigger.on, None);
        assert!(d.trigger.filter.is_empty());
        assert_eq!(
            serde_json::to_string(&d.trigger).unwrap(),
            r#"{"type":"schedule","schedule":"0 10 * * 1-5"}"#
        );
    }

    #[test]
    fn round_trips_every_field() {
        let d = LoopDefinition::from_value(&example()).unwrap();
        assert_eq!(d.name, "gitlab-issue-fixer");
        assert_eq!(d.version, 1);
        assert_eq!(d.trigger.kind, "schedule");
        assert_eq!(d.trigger.schedule.as_deref(), Some("0 10 * * 1-5"));
        assert_eq!(d.goal.kind, "issue_resolution");
        assert_eq!(d.agent.provider.as_deref(), Some("claude"));
        assert_eq!(d.agent.model.as_deref(), Some("default"));
        assert_eq!(d.context.sources.len(), 4);
        assert_eq!(d.actions[4], "create_merge_request");
        assert_eq!(d.verification.required, ["tests", "lint", "diff_scope"]);
        assert_eq!(d.stop_conditions.max_iterations, 3);
        assert_eq!(d.stop_conditions.max_runtime_minutes, 30.0);
        assert_eq!(d.stop_conditions.max_cost_usd, 5.0);
        assert_eq!(d.stop_conditions.no_progress_iterations, 2);
        assert_eq!(d.stop_conditions.mr_review_wakes, 10);
        assert_eq!(d.stop_conditions.mr_read_failures, 8);
        assert_eq!(d.human_gates, ["merge", "production_deploy"]);
        assert!(d.retry.enabled);
        assert_eq!(d.retry.max_attempts, 2);
    }

    #[test]
    fn merge_request_watch_limits_are_read_from_stop_conditions() {
        let d = LoopDefinition::from_value(&json!({
            "name": "t", "version": 1, "trigger": {"type": "manual"}, "goal": {"type": "g"},
            "stop_conditions": {"mr_review_wakes": 4, "mr_read_failures": 3},
        }))
        .unwrap();
        assert_eq!(d.stop_conditions.mr_review_wakes, 4);
        assert_eq!(d.stop_conditions.mr_read_failures, 3);
    }

    #[test]
    fn missing_top_level_required_fields_raise() {
        for key in ["name", "version", "trigger", "goal"] {
            let mut v = example();
            v.as_object_mut().unwrap().remove(key);
            assert!(err(&v).contains(key), "{key}");
        }
    }

    #[test]
    fn missing_trigger_type_and_goal_type_raise() {
        let mut v = example();
        v["trigger"] = json!({"schedule": "0 10 * * 1-5"});
        assert!(err(&v).contains("trigger.type"));
        let mut v = example();
        v["goal"] = json!({});
        assert!(err(&v).contains("goal.type"));
    }

    #[test]
    fn defaults_apply_when_optional_sections_omitted() {
        let d = LoopDefinition::from_value(&minimal()).unwrap();
        assert_eq!(d.stop_conditions, StopConditions::default());
        assert_eq!(d.stop_conditions.max_runtime_minutes, 30.0);
        assert!(d.retry.enabled && d.retry.max_attempts == 2);
        assert!(d.human_gates.is_empty() && d.actions.is_empty());
        assert!(d.context.sources.is_empty() && d.verification.required.is_empty());
        assert!(d.verifiers.is_empty());
        assert_eq!(d.verification.mode, "observe");
        assert!(!d.permissions.credentials_read);
        assert!(d.observability_enabled);
        assert_eq!(d.agent, AgentConfig::default());
    }

    #[test]
    fn verifiers_round_trip_raw_specs() {
        let mut v = example();
        v["verifiers"] = json!([
            {"name": "tests", "type": "command", "command": "pytest"},
            {"name": "diff", "type": "git_diff", "allowed_paths": ["src/"]},
        ]);
        let d = LoopDefinition::from_value(&v).unwrap();
        assert_eq!(d.verifiers, v["verifiers"].as_array().unwrap().clone());
    }

    #[test]
    fn permissions_and_observability_round_trip() {
        let mut v = example();
        v["permissions"] = json!({"credentials_read": true});
        v["observability_enabled"] = json!(false);
        let d = LoopDefinition::from_value(&v).unwrap();
        assert!(d.permissions.credentials_read);
        assert!(!d.observability_enabled);
    }

    #[test]
    fn verification_mode_is_validated() {
        let mut v = example();
        v["verification"] = json!({"required": [], "mode": "gate"});
        assert_eq!(
            LoopDefinition::from_value(&v).unwrap().verification.mode,
            "gate"
        );
        v["verification"] = json!({"mode": "strict"});
        assert_eq!(
            err(&v),
            "LoopDefinition: verification.mode must be one of ['gate', 'observe'], got 'strict'"
        );
    }

    #[test]
    fn fractional_cost_and_partial_stop_conditions() {
        let mut v = minimal();
        v["stop_conditions"] = json!({"max_cost_usd": 0.05, "max_iterations": 7});
        let d = LoopDefinition::from_value(&v).unwrap();
        assert_eq!(d.stop_conditions.max_cost_usd, 0.05);
        assert_eq!(d.stop_conditions.max_iterations, 7);
        assert_eq!(d.stop_conditions.max_runtime_minutes, 30.0);
    }

    #[test]
    fn wrong_types_are_rejected_not_panicked() {
        let mut v = minimal();
        v["actions"] = json!("modify_code");
        assert!(err(&v).contains("actions"));
        assert!(LoopDefinition::from_value(&json!([1])).is_err());
        assert!(LoopDefinition::from_value(&json!(null)).is_err());
    }

    #[test]
    fn parses_yaml_text_and_file() {
        let yaml = "name: x\nversion: 1\ntrigger:\n  type: manual\ngoal:\n  type: g\nretry:\n  enabled: false\n";
        let d = LoopDefinition::from_yaml_str(yaml, "inline").unwrap();
        assert!(!d.retry.enabled);
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("loop.yaml");
        std::fs::write(&p, yaml).unwrap();
        assert_eq!(LoopDefinition::from_yaml(&p).unwrap(), d);
        assert!(LoopDefinition::from_yaml(&dir.path().join("nope.yaml")).is_err());
        assert!(LoopDefinition::from_yaml_str("a: [", "inline").is_err());
        assert!(LoopDefinition::from_yaml_str("", "inline").is_err());
    }

    /// Every loop.yaml this checkout ships must load.
    #[test]
    fn every_shipped_loop_yaml_parses() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../loops");
        let mut seen = 0;
        for entry in std::fs::read_dir(&root).unwrap() {
            let path = entry.unwrap().path().join("loop.yaml");
            if path.exists() {
                let d = LoopDefinition::from_yaml(&path)
                    .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
                assert!(!d.name.is_empty());
                seen += 1;
            }
        }
        assert!(seen >= 10, "expected the shipped loops, found {seen}");
    }

    #[test]
    fn setup_doctor_defaults_to_disabled() {
        let d = LoopDefinition::from_value(&minimal()).unwrap();
        assert_eq!(d.setup_doctor, SetupDoctorConfig::default());
        assert!(!d.setup_doctor.enabled);
        assert_eq!(d.setup_doctor.max_attempts, 3);
        assert_eq!(d.setup_doctor.max_runtime_minutes, 25.0);
        assert_eq!(d.setup_doctor.max_cost_usd, 2.0);
    }

    #[test]
    fn setup_doctor_is_parsed() {
        let mut v = minimal();
        v["setup_doctor"] = json!({"enabled": true, "max_attempts": 4, "max_runtime_minutes": 10, "max_cost_usd": 1.5});
        let d = LoopDefinition::from_value(&v).unwrap();
        assert_eq!(
            d.setup_doctor,
            SetupDoctorConfig {
                enabled: true,
                max_attempts: 4,
                max_runtime_minutes: 10.0,
                max_cost_usd: 1.5,
            }
        );
    }

    #[test]
    fn setup_doctor_rejects_wrong_types() {
        for (field, bad) in [
            ("enabled", json!("yes")),
            ("max_attempts", json!("3")),
            ("max_runtime_minutes", json!("25")),
            ("max_cost_usd", json!("2")),
        ] {
            let mut v = minimal();
            v["setup_doctor"] = json!({ field: bad });
            assert!(
                err(&v).contains(&format!("setup_doctor.{field}")),
                "{field}"
            );
        }
    }

    #[test]
    fn gitlab_loop_enables_the_doctor() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../loops/gitlab-issue/loop.yaml");
        let d = LoopDefinition::from_yaml(&path).unwrap();
        assert!(d.setup_doctor.enabled && d.setup_doctor.max_attempts == 3);
    }

    #[test]
    fn templates_loop_yamls_parse_too() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../templates");
        if let Ok(dirs) = std::fs::read_dir(&root) {
            for entry in dirs.flatten() {
                let path = entry.path().join("loop.yaml");
                if path.exists() {
                    LoopDefinition::from_yaml(&path)
                        .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
                }
            }
        }
    }
}
