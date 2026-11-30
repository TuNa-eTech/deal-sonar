use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use dealsonar_core::{agent_cli_paths, dto::RadarStatus, CoreConfig, CoreServiceBuilder};
use dealsonar_protocol::agent::{AgentMethod, AgentRequest, FRAME_PREFIX, MAX_FRAME_BYTES};
use dealsonar_protocol::ipc::{IpcEndpoint, IpcStream};
use dealsonar_protocol::{
    parse_envelope, AuthorInfo, Body, Envelope, ExtractionInfo, ExtractionStrategy, RawPost,
    SourceInfo, SourceRef,
};
use serde_json::{json, Value};
use tokio::io::AsyncWriteExt;
use tokio::process::Command;

/// What an agent sees: the launcher the desktop wrote (on Windows, the binary with the
/// environment the `.cmd` launcher sets, since the test has no Git Bash).
struct Agent {
    launcher: PathBuf,
    data_dir: PathBuf,
    endpoint: IpcEndpoint,
}

struct Run {
    code: i32,
    stdout: String,
    stderr: String,
}

impl Run {
    fn json(&self) -> Value {
        assert_eq!(self.code, 0, "stderr: {}", self.stderr);
        serde_json::from_str(&self.stdout).unwrap()
    }
}

impl Agent {
    async fn run(&self, args: &[&str], stdin: Option<&str>) -> Run {
        let mut command = if cfg!(windows) {
            let mut command = Command::new(env!("CARGO_BIN_EXE_dealsonar-native-host"));
            command
                .arg("--agent-cli")
                .env("DEALSONAR_DATA_DIR", &self.data_dir)
                .env("DEALSONAR_IPC_PATH", self.endpoint.as_path());
            command
        } else {
            // The launcher alone must find this install: nothing comes from the agent's shell.
            let mut command = Command::new(&self.launcher);
            command
                .env_remove("DEALSONAR_DATA_DIR")
                .env_remove("DEALSONAR_IPC_PATH");
            command
        };
        let mut child = command
            .args(args)
            .stdin(if stdin.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        if let Some(text) = stdin {
            let mut input = child.stdin.take().unwrap();
            input.write_all(text.as_bytes()).await.unwrap();
        }
        let output = tokio::time::timeout(Duration::from_secs(30), child.wait_with_output())
            .await
            .unwrap()
            .unwrap();
        Run {
            code: output.status.code().unwrap_or(-1),
            stdout: String::from_utf8(output.stdout).unwrap(),
            stderr: String::from_utf8(output.stderr).unwrap(),
        }
    }
}

async fn send_extension(extension: &mut IpcStream, body: Body) {
    let envelope = Envelope::new(body);
    let bytes = serde_json::to_vec(&envelope).unwrap();
    extension
        .write_frame(&bytes, MAX_FRAME_BYTES)
        .await
        .unwrap();
    loop {
        let reply = tokio::time::timeout(
            Duration::from_secs(5),
            extension.read_frame(MAX_FRAME_BYTES),
        )
        .await
        .unwrap()
        .unwrap()
        .unwrap();
        let reply = parse_envelope(&reply).unwrap();
        if reply.reply_to.as_ref() == Some(&envelope.id) {
            assert!(!matches!(reply.body, Body::Error { .. }), "{reply:?}");
            break;
        }
    }
}

async fn connect_group_with_one_post(endpoint: &IpcEndpoint) -> IpcStream {
    let mut extension = IpcStream::connect(endpoint).await.unwrap();
    send_extension(
        &mut extension,
        Body::Hello {
            profile_id: "preview-test".into(),
            ext_version: "0.1.0".into(),
            browser: "test".into(),
            config_rev: 0,
        },
    )
    .await;
    send_extension(
        &mut extension,
        Body::SourcesDiscovered {
            sources: vec![SourceInfo {
                platform: "facebook".into(),
                kind: "group".into(),
                external_id: "123456".into(),
                name: "Cộng đồng thuê căn hộ Tân Phú".into(),
                url: "https://www.facebook.com/groups/123456".into(),
                privacy: None,
                member_count: None,
            }],
            follow: Some(true),
        },
    )
    .await;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64;
    send_extension(
        &mut extension,
        Body::PostsPush {
            run_id: dealsonar_protocol::new_ulid(),
            source_ref: SourceRef {
                platform: "facebook".into(),
                kind: "group".into(),
                external_id: "123456".into(),
            },
            posts: vec![RawPost {
                platform: "facebook".into(),
                source_external_id: "123456".into(),
                post_id: "test-0001".into(),
                permalink: "https://www.facebook.com/groups/123456/posts/100".into(),
                author: AuthorInfo {
                    name: "Tên tác giả thử nghiệm".into(),
                    external_id: None,
                    is_anonymous: false,
                },
                text: "Em cần tìm thuê căn hộ khu Tân Phú, ngân sách 7 triệu/tháng".into(),
                text_truncated: false,
                attachments: vec![],
                created_at: Some(now),
                captured_at: now,
                counts: None,
                extraction: ExtractionInfo {
                    strategy: ExtractionStrategy::Network,
                    profile_rev: 1,
                },
            }],
        },
    )
    .await;
    extension
}

fn test_endpoint(dir: &Path) -> IpcEndpoint {
    if cfg!(windows) {
        IpcEndpoint::from_path(format!(
            r"\\.\pipe\dealsonar-test-{}",
            dealsonar_protocol::new_ulid()
        ))
    } else {
        IpcEndpoint::from_path(dir.join("ipc.sock"))
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn agent_prepares_single_reviewable_draft_without_exposing_posts() {
    let temp = tempfile::tempdir().unwrap();
    let endpoint = test_endpoint(temp.path());
    let config = CoreConfig {
        data_dir: temp.path().to_owned(),
        ipc_endpoint: Some(endpoint.clone()),
        native_host_binary_path: Some(env!("CARGO_BIN_EXE_dealsonar-native-host").into()),
        preview_min_posts_before_crawl: 0,
        spawn_background_workers: false,
        ..CoreConfig::default()
    };
    let start = || {
        CoreServiceBuilder::open_for_test(config.clone())
            .unwrap()
            .with_agent_tools()
            .start()
            .unwrap()
    };
    let core = start();

    // The desktop wrote the command and the skill that names it.
    let paths = agent_cli_paths(temp.path());
    let skill = std::fs::read_to_string(&paths.skill).unwrap();
    assert!(skill.contains(&format!(
        "\"{}\" interpret",
        paths.command.to_string_lossy().replace('\\', "/")
    )));
    let agent = Agent {
        launcher: paths.command.clone(),
        data_dir: temp.path().to_owned(),
        endpoint: endpoint.clone(),
    };

    let mut unauthorized = IpcStream::connect(&endpoint).await.unwrap();
    let mut frame = FRAME_PREFIX.to_vec();
    serde_json::to_writer(
        &mut frame,
        &AgentRequest {
            token: [0; 32],
            method: AgentMethod::ListRadarSources,
            arguments: json!({}),
        },
    )
    .unwrap();
    unauthorized
        .write_frame(&frame, MAX_FRAME_BYTES)
        .await
        .unwrap();
    let reply = unauthorized
        .read_frame(MAX_FRAME_BYTES)
        .await
        .unwrap()
        .unwrap();
    assert!(serde_json::from_slice::<Value>(&reply).unwrap()["Error"].is_string());

    let extension = connect_group_with_one_post(&endpoint).await;

    let help = agent.run(&["help"], None).await;
    assert_eq!(help.code, 0);
    assert!(help.stdout.contains("dealsonar-radar interpret"));

    let sources = agent.run(&["sources"], None).await.json();
    let source = &sources["sources"][0];
    assert_eq!(source["name"], "Cộng đồng thuê căn hộ Tân Phú");

    // The agent reads the goal through the same interpretation the desktop wizard uses.
    let ambiguous = agent
        .run(
            &["interpret", "Tìm xe tải hoặc tìm hàng chở khu vực Tân Phú"],
            None,
        )
        .await
        .json();
    assert_eq!(ambiguous["needs_clarification"], true);
    assert_eq!(ambiguous["want_intent"], "any");
    assert_eq!(ambiguous["exclude_peers"], false);
    assert!(!ambiguous["clarifying_questions"]
        .as_array()
        .unwrap()
        .is_empty());
    let interpreted = agent
        .run(
            &["interpret", "-"],
            Some("Tìm người cần thuê căn hộ ở Tân Phú dưới 8 triệu"),
        )
        .await
        .json();
    assert_eq!(interpreted["want_intent"], "demand");
    assert_eq!(interpreted["needs_clarification"], false);
    assert_eq!(interpreted["suggested_sources"][0]["id"], source["id"]);
    assert_eq!(
        interpreted["excluded_audiences"][0],
        "Người cùng nghề đăng bài chào khách"
    );
    let assumptions = interpreted["assumptions"].clone();
    assert!(!assumptions.as_array().unwrap().is_empty());

    let radar_id = interpreted["draft_id"].as_str().unwrap();
    let draft = json!({
        "draft_id": radar_id, "name": "Khách thuê Tân Phú", "description": "Người cần thuê căn hộ ở Tân Phú",
        "source_ids": [source["id"]], "fields": interpreted["fields"],
        "want_intent": interpreted["want_intent"], "exclude_peers": interpreted["exclude_peers"],
        "assumptions": assumptions,
    });
    let draft_file = temp.path().join("draft.json");
    std::fs::write(&draft_file, draft.to_string()).unwrap();
    let prepared = agent
        .run(&["prepare", draft_file.to_str().unwrap()], None)
        .await
        .json();
    assert_eq!(prepared["radar_id"], radar_id);
    assert_eq!(prepared["interpretation"]["want_intent"], "demand");
    assert_eq!(prepared["interpretation"]["sources"][0], source["name"]);
    assert_eq!(prepared["interpretation"]["assumptions"], assumptions);
    assert_eq!(
        prepared["interpretation"]["excluded_audiences"][0],
        "Người cùng nghề đăng bài chào khách"
    );
    // Sending the same draft again (delivery uncertain) returns the same draft.
    let again = agent
        .run(&["prepare", "-"], Some(&draft.to_string()))
        .await
        .json();
    assert_eq!(again["radar_id"], radar_id);

    let summary = agent
        .run(&["preview", radar_id, "--wait=20"], None)
        .await
        .json();
    assert_eq!(summary["status"], "done", "{summary}");
    assert_eq!(summary["evaluated_posts"], 1);
    assert!(summary["items"].is_null());
    assert!(!summary.to_string().contains("Tên tác giả thử nghiệm"));

    // Only the person turns a Radar on.
    let activation = agent.run(&["enable", radar_id], None).await;
    assert_eq!(activation.code, 2);
    assert!(
        activation.stderr.contains("Do not retry"),
        "{}",
        activation.stderr
    );
    assert!(activation.stdout.is_empty());
    // DealSonar's own refusals exit 1 with the reason.
    let invalid = agent
        .run(&["prepare", "-"], Some("{\"draft_id\": \"x\"}"))
        .await;
    assert_eq!(invalid.code, 1);
    assert!(!invalid.stderr.trim().is_empty());
    let unknown = agent.run(&["frobnicate"], None).await;
    assert_eq!(unknown.code, 2);

    assert_eq!(core.radar_list().unwrap().len(), 1);
    assert_eq!(
        core.radar_get(radar_id).unwrap().radar.status,
        RadarStatus::Draft
    );
    let first = core.radar_preview_get(radar_id, None).unwrap();
    assert_eq!(first.items.len(), 1);
    assert!(core.lead_list(Default::default()).unwrap().items.is_empty());

    drop(extension);
    core.shutdown().await.unwrap();
    drop(core);

    let closed = agent.run(&["sources"], None).await;
    assert_eq!(closed.code, 1);
    assert!(
        closed.stderr.contains("Hãy mở ứng dụng DealSonar"),
        "{}",
        closed.stderr
    );

    let core = start();
    let reopened = core.radar_preview_get(radar_id, None).unwrap();
    assert_eq!(reopened.preview_id, first.preview_id);
    assert_eq!(reopened.source_ids, first.source_ids);
    assert_eq!(reopened.items.len(), 1);
    let active = core
        .radar_set_status_from_desktop(radar_id, RadarStatus::Active, Some(&reopened.preview_id))
        .await
        .unwrap();
    assert_eq!(active.status, RadarStatus::Active);
    core.shutdown().await.unwrap();
}
