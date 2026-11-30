//! `dealsonar-radar`: the command a local agent (Claude Code, Codex, ...) runs to prepare a Radar.
//!
//! DealSonar Desktop writes the launcher `<data_dir>/agent-cli/bin/dealsonar-radar` at every
//! start (`dealsonar_core::agent_cli_paths`). It runs this binary with `--agent-cli`, with the
//! app's data folder and IPC endpoint set. Next to it is the skill that teaches agents the
//! steps. Each subcommand is one restricted request to the running desktop core
//! (`dealsonar_core` `service/agent.rs`), the same checks the wizard's draft and preview go
//! through.
//!
//! Output: JSON on stdout. Exit codes: 0 done; 1 DealSonar refused the request or is not running
//! (the reason on stderr); 2 usage error or a command agents may not run.

use std::env;
use std::io::{self, Read};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use dealsonar_protocol::agent::{
    AgentMethod, AgentRequest, AgentResponse, FRAME_PREFIX, MAX_FRAME_BYTES, TOKEN_BYTES,
    TOKEN_FILE,
};
use dealsonar_protocol::ipc::{
    default_data_dir, resolve_ipc_endpoint, IpcEndpoint, IpcStream, DEALSONAR_IPC_PATH_ENV,
};
use serde_json::{json, Value};

const USAGE: &str = "\
dealsonar-radar: prepare a DealSonar Radar draft from a chat. DealSonar Desktop must be open.

  dealsonar-radar interpret [--profession <trade>] <goal | ->
      Read the person's goal as the DealSonar wizard does. Creates nothing.
  dealsonar-radar sources
      Connected Facebook groups a Radar can use, plan limits and a draft_id.
  dealsonar-radar prepare <draft.json | ->
      Save one draft Radar and start its preview. Same draft_id and content: same draft.
  dealsonar-radar preview <radar_id> [--wait[=<seconds>]] [--retry]
      Preview progress. --wait checks until done or error (default 180 s, at most 600).
      --retry starts a new preview after the problem is fixed.

Prints JSON. Exit 1: DealSonar refused or is not running (reason on stderr).
Exit 2: usage error, or a command only the person can do in the app.
The skill next to this command (agent-cli/skills/dealsonar-radar/SKILL.md) has the steps.
";

const DEFAULT_WAIT: Duration = Duration::from_secs(180);
const MAX_WAIT: Duration = Duration::from_secs(600);
const POLL_EVERY: Duration = Duration::from_secs(2);

#[derive(Debug, PartialEq)]
enum Command {
    Help,
    Sources,
    Interpret {
        description: Input,
        profession: Option<String>,
    },
    Prepare(Input),
    Preview {
        radar_id: String,
        retry: bool,
        wait: Option<Duration>,
    },
}

#[derive(Debug, PartialEq)]
enum Input {
    Text(String),
    File(PathBuf),
    Stdin,
}

/// Why a command line was not run; both exit with code 2.
#[derive(Debug, PartialEq)]
enum Rejected {
    Usage(String),
    /// A command only the person may do, in the app.
    Refused(String),
}

/// Runs one command line (the arguments after `--agent-cli`) and returns the exit code.
pub async fn run(args: Vec<String>) -> u8 {
    let command = match parse(&args) {
        Ok(command) => command,
        Err(Rejected::Usage(message)) => {
            eprintln!("{message}\nRun `dealsonar-radar help` for the commands.");
            return 2;
        }
        Err(Rejected::Refused(message)) => {
            eprintln!("{message}");
            return 2;
        }
    };
    match execute(command).await {
        Ok(Some(value)) => {
            println!(
                "{}",
                serde_json::to_string_pretty(&value).unwrap_or_else(|_| value.to_string())
            );
            0
        }
        Ok(None) => {
            print!("{USAGE}");
            0
        }
        Err(message) => {
            eprintln!("{message}");
            1
        }
    }
}

fn parse(args: &[String]) -> Result<Command, Rejected> {
    let usage = |text: &str| Err(Rejected::Usage(format!("dealsonar-radar: {text}")));
    let Some((sub, rest)) = args.split_first() else {
        return Ok(Command::Help);
    };
    if rest.iter().any(|arg| arg == "--help" || arg == "-h") {
        return Ok(Command::Help);
    }
    match sub.as_str() {
        "help" | "--help" | "-h" => Ok(Command::Help),
        "sources" if rest.is_empty() => Ok(Command::Sources),
        "sources" => usage("`sources` takes no arguments."),
        "interpret" => parse_interpret(rest),
        "prepare" => match rest {
            [path] if path == "-" => Ok(Command::Prepare(Input::Stdin)),
            [path] if !path.starts_with('-') => Ok(Command::Prepare(Input::File(path.into()))),
            _ => usage("usage: dealsonar-radar prepare <draft.json | ->"),
        },
        "preview" => parse_preview(rest),
        "enable" | "activate" | "start" | "on" | "set-status" | "status" | "disable" | "pause"
        | "off" | "stop" | "edit" | "update" | "delete" | "remove" | "posts" | "leads" => {
            Err(Rejected::Refused(format!(
                "dealsonar-radar {sub}: refused. Turning a Radar on or off, changing or deleting one, and \
                 reading its posts happen only in the DealSonar app. Do not retry or look for a way round it: \
                 tell the person to open DealSonar → Radar → Xem kết quả, review the posts and click Bật radar."
            )))
        }
        other => usage(&format!("unknown command `{other}`.")),
    }
}

fn parse_interpret(rest: &[String]) -> Result<Command, Rejected> {
    let mut profession = None;
    let mut words = Vec::new();
    let mut iter = rest.iter();
    while let Some(arg) = iter.next() {
        if let Some(value) = arg.strip_prefix("--profession=") {
            profession = Some(value.to_owned());
        } else if arg == "--profession" {
            let Some(value) = iter.next() else {
                return Err(Rejected::Usage(
                    "dealsonar-radar: --profession needs a value.".into(),
                ));
            };
            profession = Some(value.clone());
        } else if arg == "--" {
            words.extend(iter.by_ref().cloned());
        } else if arg.starts_with("--") {
            return Err(Rejected::Usage(format!(
                "dealsonar-radar: unknown option `{arg}`."
            )));
        } else {
            words.push(arg.clone());
        }
    }
    let profession = profession
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty());
    let description = match words.as_slice() {
        [only] if only == "-" => Input::Stdin,
        _ => {
            let text = words.join(" ");
            if text.trim().is_empty() {
                return Err(Rejected::Usage(
                    "dealsonar-radar: usage: dealsonar-radar interpret [--profession <trade>] <goal | ->"
                        .into(),
                ));
            }
            Input::Text(text)
        }
    };
    Ok(Command::Interpret {
        description,
        profession,
    })
}

fn parse_preview(rest: &[String]) -> Result<Command, Rejected> {
    let mut radar_id = None;
    let mut retry = false;
    let mut wait = None;
    for arg in rest {
        if arg == "--retry" {
            retry = true;
        } else if arg == "--wait" {
            wait = Some(DEFAULT_WAIT);
        } else if let Some(value) = arg.strip_prefix("--wait=") {
            let seconds = value
                .parse::<u64>()
                .ok()
                .filter(|s| *s > 0)
                .ok_or_else(|| {
                    Rejected::Usage(format!(
                    "dealsonar-radar: --wait takes seconds, for example --wait=120 (got `{value}`)."
                ))
                })?;
            wait = Some(Duration::from_secs(seconds).min(MAX_WAIT));
        } else if arg.starts_with('-') {
            return Err(Rejected::Usage(format!(
                "dealsonar-radar: unknown option `{arg}`."
            )));
        } else if radar_id.replace(arg.clone()).is_some() {
            return Err(Rejected::Usage(
                "dealsonar-radar: `preview` takes one radar_id.".into(),
            ));
        }
    }
    let Some(radar_id) = radar_id else {
        return Err(Rejected::Usage(
            "dealsonar-radar: usage: dealsonar-radar preview <radar_id> [--wait[=<seconds>]] [--retry]"
                .into(),
        ));
    };
    Ok(Command::Preview {
        radar_id,
        retry,
        wait,
    })
}

/// `None` for help; otherwise the reply to print.
async fn execute(command: Command) -> Result<Option<Value>, String> {
    let value = match command {
        Command::Help => return Ok(None),
        Command::Sources => call_desktop(AgentMethod::ListRadarSources, json!({})).await?,
        Command::Interpret {
            description,
            profession,
        } => {
            let description = read_input(description)?;
            let mut arguments = json!({ "description": description.trim() });
            if let Some(profession) = profession {
                arguments["user_profession"] = json!(profession);
            }
            call_desktop(AgentMethod::InterpretRadarGoal, arguments).await?
        }
        Command::Prepare(input) => {
            let text = read_input(input)?;
            let draft: Value = serde_json::from_str(&text).map_err(|error| {
                format!("dealsonar-radar prepare: the draft is not valid JSON ({error}).")
            })?;
            if !draft.is_object() {
                return Err("dealsonar-radar prepare: the draft must be one JSON object.".into());
            }
            call_desktop(AgentMethod::PrepareRadar, draft).await?
        }
        Command::Preview {
            radar_id,
            retry,
            wait,
        } => preview(radar_id, retry, wait).await?,
    };
    Ok(Some(value))
}

async fn preview(radar_id: String, retry: bool, wait: Option<Duration>) -> Result<Value, String> {
    let arguments = json!({ "radar_id": radar_id });
    let method = if retry {
        AgentMethod::RetryRadarPreview
    } else {
        AgentMethod::CheckRadarPreview
    };
    let mut progress = call_desktop(method, arguments.clone()).await?;
    let Some(wait) = wait else {
        return Ok(progress);
    };
    let deadline = Instant::now() + wait;
    while running(&progress) {
        if Instant::now() + POLL_EVERY > deadline {
            eprintln!(
                "dealsonar-radar: the preview is still running after {} s; run the same command again to keep waiting.",
                wait.as_secs()
            );
            break;
        }
        tokio::time::sleep(POLL_EVERY).await;
        progress = call_desktop(AgentMethod::CheckRadarPreview, arguments.clone()).await?;
    }
    Ok(progress)
}

fn running(progress: &Value) -> bool {
    matches!(progress["status"].as_str(), Some("crawling" | "evaluating"))
}

fn read_input(input: Input) -> Result<String, String> {
    let too_large =
        || format!("dealsonar-radar: the input is larger than {MAX_FRAME_BYTES} bytes.");
    let bytes = match input {
        Input::Text(text) => return Ok(text),
        Input::File(path) => {
            let size = std::fs::metadata(&path)
                .map_err(|error| {
                    format!("dealsonar-radar: cannot read {}: {error}.", path.display())
                })?
                .len();
            if size > MAX_FRAME_BYTES as u64 {
                return Err(too_large());
            }
            std::fs::read(&path).map_err(|error| {
                format!("dealsonar-radar: cannot read {}: {error}.", path.display())
            })?
        }
        Input::Stdin => {
            let mut bytes = Vec::new();
            io::stdin()
                .take(MAX_FRAME_BYTES as u64 + 1)
                .read_to_end(&mut bytes)
                .map_err(|error| format!("dealsonar-radar: cannot read stdin: {error}."))?;
            if bytes.len() > MAX_FRAME_BYTES {
                return Err(too_large());
            }
            bytes
        }
    };
    String::from_utf8(bytes).map_err(|_| "dealsonar-radar: the input is not UTF-8 text.".into())
}

async fn call_desktop(method: AgentMethod, arguments: Value) -> Result<Value, String> {
    const UNAVAILABLE: &str =
        "Không kết nối được với DealSonar. Hãy mở ứng dụng DealSonar rồi thử lại.";
    let custom_data_dir = env::var_os("DEALSONAR_DATA_DIR").filter(|value| !value.is_empty());
    let data_dir = match &custom_data_dir {
        Some(value) => PathBuf::from(value),
        None => default_data_dir().map_err(|_| UNAVAILABLE)?,
    };
    let endpoint =
        if cfg!(unix) && env::var_os(DEALSONAR_IPC_PATH_ENV).is_none() && custom_data_dir.is_some()
        {
            IpcEndpoint::from_path(data_dir.join("ipc.sock"))
        } else {
            resolve_ipc_endpoint().map_err(|_| UNAVAILABLE)?
        };
    let token: [u8; TOKEN_BYTES] = std::fs::read(data_dir.join(TOKEN_FILE))
        .map_err(|_| UNAVAILABLE)?
        .try_into()
        .map_err(|_| UNAVAILABLE)?;
    let mut frame = FRAME_PREFIX.to_vec();
    serde_json::to_writer(
        &mut frame,
        &AgentRequest {
            token,
            method,
            arguments,
        },
    )
    .map_err(|_| "Không đóng gói được yêu cầu Radar.")?;
    if frame.len() > MAX_FRAME_BYTES {
        return Err("Yêu cầu Radar quá lớn.".into());
    }
    let response = tokio::time::timeout(Duration::from_secs(15), async {
        let mut stream = IpcStream::connect(&endpoint)
            .await
            .map_err(|_| UNAVAILABLE)?;
        stream
            .write_frame(&frame, MAX_FRAME_BYTES)
            .await
            .map_err(|_| UNAVAILABLE)?;
        let response = stream
            .read_frame(MAX_FRAME_BYTES)
            .await
            .map_err(|_| UNAVAILABLE)?
            .ok_or(UNAVAILABLE)?;
        serde_json::from_slice::<AgentResponse>(&response).map_err(|_| UNAVAILABLE)
    })
    .await
    .map_err(|_| "DealSonar không phản hồi trong 15 giây. Kiểm tra Radar trước khi thử lại.")??;
    match response {
        AgentResponse::Ok(value) => Ok(value),
        AgentResponse::Error(message) => Err(message),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(line: &[&str]) -> Vec<String> {
        line.iter().map(|arg| arg.to_string()).collect()
    }

    #[test]
    fn interpret_joins_the_goal_and_reads_profession() {
        assert_eq!(
            parse(&args(&[
                "interpret",
                "--profession",
                "môi giới",
                "Tìm",
                "khách thuê"
            ])),
            Ok(Command::Interpret {
                description: Input::Text("Tìm khách thuê".into()),
                profession: Some("môi giới".into()),
            })
        );
        assert_eq!(
            parse(&args(&["interpret", "-"])),
            Ok(Command::Interpret {
                description: Input::Stdin,
                profession: None
            })
        );
        assert!(matches!(
            parse(&args(&["interpret"])),
            Err(Rejected::Usage(_))
        ));
        assert!(matches!(
            parse(&args(&["interpret", "--profession"])),
            Err(Rejected::Usage(_))
        ));
    }

    #[test]
    fn preview_options() {
        assert_eq!(
            parse(&args(&["preview", "01ABC", "--wait=900", "--retry"])),
            Ok(Command::Preview {
                radar_id: "01ABC".into(),
                retry: true,
                wait: Some(MAX_WAIT)
            })
        );
        assert_eq!(
            parse(&args(&["preview", "--wait", "01ABC"])),
            Ok(Command::Preview {
                radar_id: "01ABC".into(),
                retry: false,
                wait: Some(DEFAULT_WAIT)
            })
        );
        for bad in [
            &["preview"][..],
            &["preview", "a", "b"],
            &["preview", "a", "--wait=soon"],
            &["preview", "a", "--fast"],
        ] {
            assert!(
                matches!(parse(&args(bad)), Err(Rejected::Usage(_))),
                "{bad:?}"
            );
        }
    }

    #[test]
    fn prepare_takes_one_file_or_stdin() {
        assert_eq!(
            parse(&args(&["prepare", "draft.json"])),
            Ok(Command::Prepare(Input::File("draft.json".into())))
        );
        assert_eq!(
            parse(&args(&["prepare", "-"])),
            Ok(Command::Prepare(Input::Stdin))
        );
        assert!(matches!(
            parse(&args(&["prepare"])),
            Err(Rejected::Usage(_))
        ));
    }

    #[test]
    fn app_only_commands_are_refused() {
        for sub in ["enable", "activate", "set-status", "delete", "posts"] {
            let Err(Rejected::Refused(text)) = parse(&args(&[sub, "01ABC"])) else {
                panic!("{sub} should be refused");
            };
            assert!(text.contains("Do not retry"), "{text}");
        }
        assert!(matches!(
            parse(&args(&["frobnicate"])),
            Err(Rejected::Usage(_))
        ));
        assert_eq!(parse(&args(&[])), Ok(Command::Help));
        assert_eq!(parse(&args(&["sources", "--help"])), Ok(Command::Help));
    }

    #[test]
    fn waits_only_while_the_preview_runs() {
        assert!(running(&json!({ "status": "crawling" })));
        assert!(running(&json!({ "status": "evaluating" })));
        for done in ["done", "error", "not_started"] {
            assert!(!running(&json!({ "status": done })));
        }
    }
}
