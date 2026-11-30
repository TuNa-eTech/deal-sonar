//! Local request format shared by the `dealsonar-radar` agent command (native host
//! `--agent-cli`) and the desktop core, and the names the launcher and skill use.

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const FRAME_PREFIX: &[u8] = b"DealSonarAgent/1\n";
pub const MAX_FRAME_BYTES: usize = 1024 * 1024;
pub const TOKEN_FILE: &str = "agent-access";
pub const TOKEN_BYTES: usize = 32;

/// First argument that starts the native host as the agent command instead of the Chrome relay.
pub const AGENT_CLI_FLAG: &str = "--agent-cli";
/// Folder under the data directory that holds the launchers (`bin/`) and the skill (`skills/`).
pub const AGENT_CLI_DIR: &str = "agent-cli";
/// The command agents run, as the launcher in `<data_dir>/agent-cli/bin` is named.
pub const AGENT_CLI_COMMAND: &str = "dealsonar-radar";
/// The skill that teaches agents the command, in `<data_dir>/agent-cli/skills/<name>/SKILL.md`.
pub const AGENT_SKILL_NAME: &str = "dealsonar-radar";

#[derive(Serialize, Deserialize)]
pub struct AgentRequest {
    pub token: [u8; TOKEN_BYTES],
    pub method: AgentMethod,
    pub arguments: Value,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentMethod {
    ListRadarSources,
    InterpretRadarGoal,
    PrepareRadar,
    CheckRadarPreview,
    RetryRadarPreview,
}

#[derive(Serialize, Deserialize)]
pub enum AgentResponse {
    Ok(Value),
    Error(String),
}
