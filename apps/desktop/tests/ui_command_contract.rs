//! Comprehensive UI <-> Desktop Command Contract Integration Test (`03-desktop.md §4`, `api.ts`).
//!
//! Exercises all 54 domain commands consumed by `apps/desktop/ui/src/lib/api.ts` plus
//! `open_external_url`, autostart synchronization, startup Chrome Native Host manifest refresh,
//! OS notification hooks, real-time `CoreEvent` broadcasting, Ed25519 Personal/Pro licensing,
//! redacted diagnostic bundles, and data lifecycle operations.

use std::fs;
use std::io::Read;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use dealsonar_core::dto::PlanTier;
use dealsonar_core::{CoreConfig, CoreEvent, LicensePayload, LicenseSigner, OsNotification};
use dealsonar_desktop::commands::invoke_command_json;
use dealsonar_desktop::state::DesktopState;
use dealsonar_protocol::ipc::{IpcEndpoint, IpcStream};
use dealsonar_protocol::{
    parse_envelope, write_envelope_async, AuthorInfo, Body, Envelope, ExtractionInfo,
    ExtractionStrategy, RawPost, SourceInfo, SourcePrivacy, SourceRef, MAX_EXT_TO_HOST_BYTES,
    MAX_HOST_TO_EXT_BYTES,
};
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

/// Minimal local HTTP server mocking Telegram Bot API (`getMe`, `getUpdates`, `sendMessage`).
async fn spawn_mock_telegram_server() -> (String, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind mock telegram server");
    let addr = listener.local_addr().expect("local addr");
    let updates_served = Arc::new(AtomicUsize::new(0));

    let handle = tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                break;
            };
            let updates_counter = Arc::clone(&updates_served);
            tokio::spawn(async move {
                let mut buf = vec![0u8; 8192];
                let Ok(n) = stream.read(&mut buf).await else {
                    return;
                };
                if n == 0 {
                    return;
                }
                let req = String::from_utf8_lossy(&buf[..n]);
                let first_line = req.lines().next().unwrap_or("");

                let body_json = if first_line.contains("/getMe") {
                    json!({
                        "ok": true,
                        "result": {
                            "id": 99887766_i64,
                            "is_bot": true,
                            "first_name": "DealSonar Bot",
                            "username": "DealSonarTestBot"
                        }
                    })
                } else if first_line.contains("/getUpdates") {
                    let prev = updates_counter.fetch_add(1, Ordering::SeqCst);
                    if prev == 0 {
                        json!({
                            "ok": true,
                            "result": [{
                                "update_id": 1001,
                                "message": {
                                    "message_id": 1,
                                    "date": 1730000000,
                                    "text": "/start dealsonar",
                                    "chat": {
                                        "id": 55667788_i64,
                                        "type": "private",
                                        "first_name": "Anh",
                                        "username": "anhtu_bds"
                                    }
                                }
                            }]
                        })
                    } else {
                        json!({ "ok": true, "result": [] })
                    }
                } else if first_line.contains("/sendMessage") {
                    json!({
                        "ok": true,
                        "result": {
                            "message_id": 4242,
                            "date": 1730000010,
                            "chat": { "id": 55667788_i64, "type": "private" }
                        }
                    })
                } else {
                    json!({ "ok": true, "result": true })
                };

                let body_bytes = serde_json::to_vec(&body_json).unwrap();
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body_bytes.len()
                );
                let _ = stream.write_all(resp.as_bytes()).await;
                let _ = stream.write_all(&body_bytes).await;
            });
        }
    });

    (format!("http://{addr}"), handle)
}

/// A Unix socket under `dir`, or a uniquely named pipe on Windows (which has no socket files).
fn test_endpoint(dir: &std::path::Path, name: &str) -> IpcEndpoint {
    #[cfg(windows)]
    {
        let _ = (dir, name);
        IpcEndpoint::from_path(format!(
            r"\\.\pipe\dealsonar-test-{}",
            dealsonar_protocol::new_ulid()
        ))
    }
    #[cfg(not(windows))]
    {
        IpcEndpoint::from_path(dir.join(name))
    }
}

/// The `path` field of a Chrome Native Host manifest. Parsed rather than substring-matched because
/// JSON escapes Windows path separators (`C:\\Users` is stored as `C:\\\\Users`).
fn manifest_host_path(manifest_raw: &str) -> String {
    serde_json::from_str::<Value>(manifest_raw).expect("manifest is valid JSON")["path"]
        .as_str()
        .expect("manifest has a string `path`")
        .to_owned()
}

async fn recv_ipc_env(stream: &mut IpcStream) -> Envelope {
    let bytes = tokio::time::timeout(
        Duration::from_secs(3),
        stream.read_frame(MAX_HOST_TO_EXT_BYTES),
    )
    .await
    .expect("IPC read timeout")
    .expect("IPC frame ok")
    .expect("IPC stream open");
    parse_envelope(&bytes).expect("parse host envelope")
}

async fn recv_ipc_reply(stream: &mut IpcStream, expected_id: &str) -> Envelope {
    loop {
        let env = recv_ipc_env(stream).await;
        if env.reply_to.as_deref() == Some(expected_id) {
            return env;
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn full_ui_to_desktop_command_contract_and_lifecycle() {
    std::env::set_var("DEALSONAR_DISABLE_BROWSER_SPAWN", "1");

    let tmp = tempfile::Builder::new()
        .prefix("ds-ui-")
        .tempdir_in("/tmp")
        .unwrap_or_else(|_| tempfile::tempdir().expect("tempdir"));
    let data_dir = tmp.path().join("data");
    let ipc_sock = test_endpoint(tmp.path(), "ipc.sock");
    let manifest_path = tmp.path().join("com.dealsonar.host.json");
    let bin_v1 = tmp.path().join("bin-v1").join("dealsonar-native-host");
    let bin_v2 = tmp.path().join("bin-v2").join("dealsonar-native-host");
    fs::create_dir_all(bin_v1.parent().unwrap()).unwrap();
    fs::create_dir_all(bin_v2.parent().unwrap()).unwrap();
    fs::write(&bin_v1, b"#!/bin/sh\n").unwrap();
    fs::write(&bin_v2, b"#!/bin/sh\n").unwrap();

    let (tg_base_url, tg_server) = spawn_mock_telegram_server().await;

    let os_notifications: Arc<Mutex<Vec<OsNotification>>> = Arc::new(Mutex::new(Vec::new()));
    let os_notifications_clone = Arc::clone(&os_notifications);
    let os_hook = Arc::new(move |notif: OsNotification| {
        os_notifications_clone.lock().unwrap().push(notif);
    });

    let signer = LicenseSigner::generate_for_test();
    let verifier = signer.verifier();

    let cfg = CoreConfig {
        data_dir: data_dir.clone(),
        logs_dir: Some(data_dir.join("logs")),
        ipc_endpoint: Some(ipc_sock.clone()),
        chrome_manifest_path: Some(manifest_path.clone()),
        native_host_binary_path: Some(bin_v1.clone()),
        batch_trigger_count: 1,
        batch_max_wait_ms: 0,
        spawn_background_workers: false,
        ..CoreConfig::default()
    };

    let builder = dealsonar_core::CoreServiceBuilder::open_for_test(cfg.clone())
        .expect("open_for_test")
        .with_license_verifier(verifier)
        .with_telegram_api_base_url(&tg_base_url)
        .expect("telegram base url")
        .with_os_notification_hook(os_hook);
    let core = Arc::new(builder.start().expect("start core"));
    let state = DesktopState::from_core(core, data_dir.clone(), bin_v1.clone());

    let mut event_rx = state.core().subscribe_events();

    // ------------------------------------------------------------------------
    // 1. Settings & Autostart Sync (including graceful dev-env error handling)
    // ------------------------------------------------------------------------
    let autostart_calls: Arc<Mutex<Vec<bool>>> = Arc::new(Mutex::new(Vec::new()));
    let autostart_calls_clone = Arc::clone(&autostart_calls);
    state.set_autostart_sync_hook(Some(Arc::new(move |enabled| {
        autostart_calls_clone.lock().unwrap().push(enabled);
        if !enabled {
            return Err("LaunchAgent unavailable in unbundled dev binary".to_string());
        }
        Ok(())
    })));

    let initial_settings = invoke_command_json(&state, "settings_get", json!({}))
        .await
        .expect("settings_get");
    assert_eq!(initial_settings["launch_at_login"], json!(true));
    assert_eq!(initial_settings["daily_summary_enabled"], json!(true));
    assert_eq!(initial_settings["daily_summary_time"], json!("21:00"));

    let updated_settings = invoke_command_json(
        &state,
        "settings_set",
        json!({
            "patch": {
                "privacy_consent_accepted": true,
                "onboarding_completed": true,
                "launch_at_login": false,
                "daily_ai_post_cap": 1500,
                "os_notifications_enabled": true,
                "daily_summary_enabled": false,
                "daily_summary_time": "7:30"
            }
        }),
    )
    .await
    .expect("settings_set must succeed even if autostart returns non-fatal error");
    assert_eq!(updated_settings["daily_summary_enabled"], json!(false));
    assert_eq!(updated_settings["daily_summary_time"], json!("07:30"));
    assert!(invoke_command_json(
        &state,
        "settings_set",
        json!({ "patch": { "daily_summary_time": "25:00" } }),
    )
    .await
    .is_err());
    assert_eq!(updated_settings["privacy_consent_accepted"], json!(true));
    assert_eq!(updated_settings["launch_at_login"], json!(false));
    assert_eq!(autostart_calls.lock().unwrap().as_slice(), &[false]);

    // ------------------------------------------------------------------------
    // 2. AI Probe & Set Provider
    // ------------------------------------------------------------------------
    let probe_all = invoke_command_json(&state, "ai_probe", json!({ "provider": null }))
        .await
        .expect("ai_probe all");
    assert!(probe_all["claude_cli"].is_object());
    assert!(probe_all["codex_cli"].is_object());
    assert!(probe_all["agy_cli"].is_object());

    let after_ai_set = invoke_command_json(
        &state,
        "ai_set_provider",
        json!({
            "provider": "claude_cli",
            "model_tiers": { "fast": "haiku", "smart": "sonnet" }
        }),
    )
    .await
    .expect("ai_set_provider");
    assert_eq!(after_ai_set["ai_provider"], json!("claude_cli"));

    // ------------------------------------------------------------------------
    // 3. Templates (`template_list`, `template_get`)
    // ------------------------------------------------------------------------
    let templates = invoke_command_json(&state, "template_list", json!({}))
        .await
        .expect("template_list");
    let tpl_arr = templates.as_array().expect("templates array");
    assert!(
        tpl_arr.len() >= 7,
        "all 7 embedded templates must be available"
    );

    let bds_tpl = invoke_command_json(&state, "template_get", json!({ "id": "bds.khach-thue" }))
        .await
        .expect("template_get bds.khach-thue");
    assert_eq!(bds_tpl["id"], json!("bds.khach-thue"));

    // ------------------------------------------------------------------------
    // 4. Chrome Connect & Manifest Installation
    // ------------------------------------------------------------------------
    let ext_id = "abcdefghijklmnopqrstuvwxyzabcdef";
    let chrome_res = invoke_command_json(
        &state,
        "chrome_connect",
        json!({
            "extension_id": ext_id,
            "resume_crawl": false
        }),
    )
    .await
    .expect("chrome_connect");
    assert_eq!(chrome_res["native_host_installed"], json!(true));
    let manifest_raw_v1 = fs::read_to_string(&manifest_path).expect("read manifest v1");
    assert_eq!(
        manifest_host_path(&manifest_raw_v1),
        bin_v1.to_string_lossy(),
        "manifest must point at the installed native host binary"
    );
    assert!(manifest_raw_v1.contains(ext_id));

    // ------------------------------------------------------------------------
    // 5. Sources (`source_list`, `source_follow`, `source_set_priority`, `source_crawl_now`, `source_unfollow`)
    // ------------------------------------------------------------------------
    let auto_disconnected_err = invoke_command_json(
        &state,
        "chrome_set_automatic_scanning",
        json!({ "enabled": true }),
    )
    .await
    .expect_err("chrome_set_automatic_scanning must fail when disconnected");
    assert_eq!(auto_disconnected_err.code(), "validation_error");

    let mut ipc_client = IpcStream::connect(&ipc_sock).await.expect("connect ipc");
    write_envelope_async(
        &mut ipc_client,
        &Envelope::new(Body::Hello {
            profile_id: "Profile 1".to_string(),
            ext_version: "0.1.0".to_string(),
            browser: "Chrome/131.0".to_string(),
            config_rev: 0,
        }),
        MAX_EXT_TO_HOST_BYTES,
    )
    .await
    .unwrap();
    let _hello_ok = recv_ipc_env(&mut ipc_client).await;
    let _initial_cfg = recv_ipc_env(&mut ipc_client).await;

    let auto_on = invoke_command_json(
        &state,
        "chrome_set_automatic_scanning",
        json!({ "enabled": true }),
    )
    .await
    .expect("chrome_set_automatic_scanning true");
    assert_eq!(auto_on["automatic_scanning"], json!(true));
    assert!(auto_on["runtime_checked_at"].is_i64());
    let auto_on_env = recv_ipc_env(&mut ipc_client).await;
    assert_eq!(auto_on_env.body, Body::CrawlSetAutomatic { enabled: true });

    let auto_off = invoke_command_json(
        &state,
        "chrome_set_automatic_scanning",
        json!({ "enabled": false }),
    )
    .await
    .expect("chrome_set_automatic_scanning false");
    assert_eq!(auto_off["automatic_scanning"], json!(false));
    let auto_off_env = recv_ipc_env(&mut ipc_client).await;
    assert_eq!(
        auto_off_env.body,
        Body::CrawlSetAutomatic { enabled: false }
    );

    write_envelope_async(
        &mut ipc_client,
        &Envelope::new(Body::SourcesDiscovered {
            follow: Some(false),
            sources: vec![SourceInfo {
                platform: "facebook".to_string(),
                kind: "group".to_string(),
                external_id: "fb_group_cau_giay_01".to_string(),
                name: "Thuê Nhà Căn Hộ Cầu Giấy Hà Nội".to_string(),
                url: "https://www.facebook.com/groups/fb_group_cau_giay_01/".to_string(),
                privacy: Some(SourcePrivacy::Public),
                member_count: Some(85_000),
            }],
        }),
        MAX_EXT_TO_HOST_BYTES,
    )
    .await
    .unwrap();
    let _disc_ack = recv_ipc_env(&mut ipc_client).await;

    let sources = invoke_command_json(&state, "source_list", json!({}))
        .await
        .expect("source_list");
    let source_id = sources[0]["id"].as_str().expect("source id").to_string();
    // Weekly-review numbers reach the UI: counts are numbers, timestamps are null until a lead exists.
    assert_eq!(sources[0]["posts_7d"], json!(0));
    assert_eq!(sources[0]["leads_7d"], json!(0));
    assert!(sources[0]["last_lead_at"].is_null());
    assert!(sources[0]["first_post_at"].is_null());

    let followed = invoke_command_json(&state, "source_follow", json!({ "id": source_id }))
        .await
        .expect("source_follow");
    assert_eq!(followed["followed"], json!(true));
    let _cfg_after_follow = recv_ipc_env(&mut ipc_client).await;

    let prioritized = invoke_command_json(
        &state,
        "source_set_priority",
        json!({ "id": source_id, "priority": true }),
    )
    .await
    .expect("source_set_priority");
    assert_eq!(prioritized["priority"], json!(true));
    let _cfg_after_prio = recv_ipc_env(&mut ipc_client).await;

    let crawl_now = invoke_command_json(
        &state,
        "source_crawl_now",
        json!({ "id": source_id, "reason": "manual" }),
    )
    .await
    .expect("source_crawl_now");
    assert_eq!(crawl_now["queued"], json!(true));
    let _crawl_req_env = recv_ipc_env(&mut ipc_client).await;

    let unfollowed = invoke_command_json(&state, "source_unfollow", json!({ "id": source_id }))
        .await
        .expect("source_unfollow");
    assert_eq!(unfollowed["followed"], json!(false));
    let _cfg_after_unfollow = recv_ipc_env(&mut ipc_client).await;

    let _ = invoke_command_json(&state, "source_follow", json!({ "id": source_id }))
        .await
        .expect("re-follow source");
    let _cfg_after_refollow = recv_ipc_env(&mut ipc_client).await;

    // ------------------------------------------------------------------------
    // 6. Radars, Suggest Fields, Preview & Rulesets
    // ------------------------------------------------------------------------
    let suggested = invoke_command_json(
        &state,
        "radar_suggest_fields",
        json!({
            "input": {
                "description": "Tìm khách cần thuê căn hộ chung cư khu vực Cầu Giấy tài chính 10-16 triệu/tháng",
                "user_profession": "Môi giới BĐS cho thuê",
                "language_hint": "vi"
            }
        }),
    )
    .await
    .expect("radar_suggest_fields");
    assert!(suggested["fields"].as_array().is_some());
    // The desktop wizard receives the shared interpretation: side, excluded audience, assumptions.
    assert_eq!(suggested["want_intent"], json!("demand"));
    assert_eq!(suggested["side_ambiguous"], json!(false));
    assert_eq!(suggested["exclude_roles"], json!(["peer"]));
    assert!(suggested["assumptions"]
        .as_array()
        .is_some_and(|items| !items.is_empty()));

    let created_radar = invoke_command_json(
        &state,
        "radar_create_draft",
        json!({
            "input": {
                "name": "Khách thuê chung cư Cầu Giấy",
                "template_id": "bds.khach-thue",
                "description": "Người đang cần thuê căn hộ chung cư ở Cầu Giấy, ngân sách dưới 16 triệu/tháng",
                "user_profession": "Môi giới cho thuê căn hộ",
                "language_hint": "vi",
                "fields": bds_tpl["fields"],
                "match_policy": bds_tpl["match_policy"],
                "source_ids": [source_id],
                "notify": { "mode": "instant", "min_score": 0.6 }
            }
        }),
    )
    .await
    .expect("radar_create_draft");
    let radar_id = created_radar["radar"]["id"]
        .as_str()
        .expect("radar_id")
        .to_string();
    let radar_version_id = created_radar["current_version_data"]["id"]
        .as_str()
        .expect("radar_version_id")
        .to_string();

    let radar_detail = invoke_command_json(&state, "radar_get", json!({ "id": radar_id }))
        .await
        .expect("radar_get");
    assert_eq!(
        radar_detail["radar"]["name"],
        json!("Khách thuê chung cư Cầu Giấy")
    );

    let updated_radar = invoke_command_json(
        &state,
        "radar_update",
        json!({
            "input": {
                "id": radar_id,
                "name": "Khách thuê căn hộ Cầu Giấy VIP"
            }
        }),
    )
    .await
    .expect("radar_update");
    assert_eq!(
        updated_radar["detail"]["radar"]["name"],
        json!("Khách thuê căn hộ Cầu Giấy VIP")
    );

    let radar_list = invoke_command_json(&state, "radar_list", json!({}))
        .await
        .expect("radar_list");
    assert_eq!(radar_list.as_array().unwrap().len(), 1);
    // Weekly-review numbers: no feedback yet, so no wrong rate and no top reason.
    assert_eq!(radar_list[0]["leads_7d"], json!(0));
    assert_eq!(radar_list[0]["feedback_7d"], json!(0));
    assert_eq!(radar_list[0]["wrong_7d"], json!(0));
    assert!(radar_list[0].get("wrong_rate_7d").is_none());
    assert!(radar_list[0].get("top_wrong_reason").is_none());

    let rulesets = invoke_command_json(
        &state,
        "ruleset_list",
        json!({ "radar_id": radar_id, "radar_version_id": null }),
    )
    .await
    .expect("ruleset_list");
    assert!(!rulesets.as_array().unwrap().is_empty());
    let seed_body = rulesets[0]["body"].clone();

    let saved_user_rs = invoke_command_json(
        &state,
        "ruleset_save_user",
        json!({
            "radar_id": radar_id,
            "radar_version_id": radar_version_id,
            "body": seed_body
        }),
    )
    .await
    .expect("ruleset_save_user");
    assert_eq!(saved_user_rs["origin"], json!("user"));

    let preview_started = invoke_command_json(
        &state,
        "radar_preview_start",
        json!({ "input": { "radar_id": radar_id } }),
    )
    .await
    .expect("radar_preview_start");
    let preview_id = preview_started["preview_id"].as_str().unwrap().to_string();
    let _preview_crawl_req = recv_ipc_env(&mut ipc_client).await;

    let preview_got = invoke_command_json(
        &state,
        "radar_preview_get",
        json!({ "radar_id": radar_id, "preview_id": preview_id }),
    )
    .await
    .expect("radar_preview_get");
    assert_eq!(preview_got["radar_id"], json!(radar_id));

    let activation_without_preview = invoke_command_json(
        &state,
        "radar_set_status",
        json!({ "id": radar_id, "status": "active" }),
    )
    .await
    .expect_err("a draft must be reviewed before desktop activation");
    assert!(activation_without_preview.to_string().contains("xem thử"));
    // The rest of this test exercises IPC ingestion with a radar fixture.
    state
        .core()
        .radar_set_status(&radar_id, dealsonar_core::dto::RadarStatus::Active)
        .await
        .expect("activate fixture for pipeline");

    let _cfg_after_active = recv_ipc_env(&mut ipc_client).await;

    // ------------------------------------------------------------------------
    // 7. Push Posts -> Pipeline -> Leads, Posts, Rejected Evals, Contacts, Blocklist
    // ------------------------------------------------------------------------
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64;
    let push_env = Envelope::new(Body::PostsPush {
        run_id: dealsonar_protocol::new_ulid(),
        source_ref: SourceRef {
            platform: "facebook".to_string(),
            kind: "group".to_string(),
            external_id: "fb_group_cau_giay_01".to_string(),
        },
        posts: vec![
            RawPost {
                platform: "facebook".to_string(),
                source_external_id: "fb_group_cau_giay_01".to_string(),
                post_id: "fb_post_demand_101".to_string(),
                permalink: "https://www.facebook.com/groups/fb_group_cau_giay_01/posts/101/"
                    .to_string(),
                author: AuthorInfo {
                    name: "Nguyễn Minh Anh".to_string(),
                    external_id: Some("fb_user_khach_thue".to_string()),
                    is_anonymous: false,
                },
                text: "Gia đình mình cần thuê căn hộ chung cư 2PN khu vực Cầu Giấy hoặc Dịch Vọng, ngân sách 13 triệu/tháng, dọn vào ở ngay tuần này. Ai có căn phù hợp liên hệ mình số 0912345678 nhé!".to_string(),
                text_truncated: false,
                attachments: Vec::new(),
                created_at: Some(now_ms - 60_000),
                captured_at: now_ms,
                counts: None,
                extraction: ExtractionInfo {
                    strategy: ExtractionStrategy::Dom,
                    profile_rev: 1,
                },
            },
            RawPost {
                platform: "facebook".to_string(),
                source_external_id: "fb_group_cau_giay_01".to_string(),
                post_id: "fb_post_supply_spam_102".to_string(),
                permalink: "https://www.facebook.com/groups/fb_group_cau_giay_01/posts/102/"
                    .to_string(),
                author: AuthorInfo {
                    name: "Kho Nhà Đẹp".to_string(),
                    external_id: Some("fb_user_broker_spam".to_string()),
                    is_anonymous: false,
                },
                text: "Chính chủ cho thuê gấp giỏ hàng 50 căn hộ chung cư Cầu Giấy hoa hồng cao cho CTV môi giới inbox ngay".to_string(),
                text_truncated: false,
                attachments: Vec::new(),
                created_at: Some(now_ms - 30_000),
                captured_at: now_ms,
                counts: None,
                extraction: ExtractionInfo {
                    strategy: ExtractionStrategy::Dom,
                    profile_rev: 1,
                },
            },
        ],
    });
    write_envelope_async(&mut ipc_client, &push_env, MAX_EXT_TO_HOST_BYTES)
        .await
        .unwrap();
    let push_ack = recv_ipc_reply(&mut ipc_client, &push_env.id).await;
    assert_eq!(
        push_ack.body,
        Body::Ack {
            accepted: 2,
            duplicates: 0
        }
    );

    for _ in 0..3 {
        state.core().tick_workers_now().await.expect("tick workers");
    }

    let leads_resp = invoke_command_json(
        &state,
        "lead_list",
        json!({
            "query": {
                "radar_id": radar_id,
                "status": ["new"],
                "include_weak": true,
                "limit": 20
            }
        }),
    )
    .await
    .expect("lead_list");
    let lead_items = leads_resp["items"].as_array().expect("lead items");
    let dbg_rejected = invoke_command_json(
        &state,
        "evaluation_list_rejected",
        json!({ "radar_id": radar_id, "limit": 30 }),
    )
    .await
    .expect("evaluation_list_rejected");
    assert_eq!(
        lead_items.len(),
        1,
        "expected 1 lead, got leads={leads_resp}, rejected={dbg_rejected}"
    );
    assert!(
        !os_notifications.lock().unwrap().is_empty(),
        "OS notification hook must fire when instant lead arrives before Telegram is paired; lead={}",
        lead_items[0]
    );

    let mut saw_lead_new = false;
    while let Ok(ev) = event_rx.try_recv() {
        if ev.event_name() == "lead:new" {
            saw_lead_new = true;
        }
    }
    assert!(
        saw_lead_new,
        "CoreEvent::LeadNew ('lead:new') must be broadcast"
    );
    let lead_id = lead_items[0]["id"].as_str().unwrap().to_string();
    let eval_id = lead_items[0]["evaluation_id"].as_str().unwrap().to_string();
    let post_id = lead_items[0]["post_id"].as_str().unwrap().to_string();

    let lead_detail = invoke_command_json(&state, "lead_get", json!({ "id": lead_id }))
        .await
        .expect("lead_get");
    assert_eq!(lead_detail["lead"]["id"], json!(lead_id));

    // `lead_set_status`: set CRM fields -> omit CRM fields (preserve) -> explicit null (clear)
    let st_contacted = invoke_command_json(
        &state,
        "lead_set_status",
        json!({
            "id": lead_id,
            "status": "contacted",
            "note": "Đã gọi hẹn xem căn hộ lúc 18h",
            "tags": ["vip", "2pn"],
            "follow_up_at": 1_760_086_400_000_i64
        }),
    )
    .await
    .expect("lead_set_status with crm");
    assert_eq!(st_contacted["lead"]["status"], json!("contacted"));

    let st_omitted = invoke_command_json(
        &state,
        "lead_set_status",
        json!({
            "id": lead_id,
            "status": "negotiating"
        }),
    )
    .await
    .expect("lead_set_status omitted crm");
    assert_eq!(
        st_omitted["lead"]["note"],
        json!("Đã gọi hẹn xem căn hộ lúc 18h")
    );
    assert_eq!(
        st_omitted["lead"]["follow_up_at"],
        json!(1_760_086_400_000_i64)
    );

    let st_cleared = invoke_command_json(
        &state,
        "lead_set_status",
        json!({
            "id": lead_id,
            "status": "won",
            "follow_up_at": null
        }),
    )
    .await
    .expect("lead_set_status explicit null");
    assert_eq!(st_cleared["lead"]["status"], json!("won"));
    assert_eq!(st_cleared["lead"]["follow_up_at"], Value::Null);
    assert_eq!(
        st_cleared["lead"]["note"],
        json!("Đã gọi hẹn xem căn hộ lúc 18h")
    );

    let after_field = invoke_command_json(
        &state,
        "lead_update_field",
        json!({
            "id": lead_id,
            "field_key": "price",
            "value": {"min":13_500_000,"max":13_500_000,"currency":"VND","period":"month"},
            "raw": "13.5 triệu/tháng"
        }),
    )
    .await
    .expect("lead_update_field");
    assert_eq!(
        after_field["lead"]["fields"]["price"]["source"],
        json!("user")
    );

    let fb_res = invoke_command_json(
        &state,
        "lead_feedback",
        json!({
            "input": {
                "evaluation_id": eval_id,
                "lead_id": lead_id,
                "label": "correct",
                "origin": "app"
            }
        }),
    )
    .await
    .expect("lead_feedback");
    assert!(fb_res["feedback_id"].as_str().is_some());

    let got_post = invoke_command_json(&state, "post_get", json!({ "id": post_id }))
        .await
        .expect("post_get");
    assert_eq!(got_post["external_id"], json!("fb_post_demand_101"));

    let scanned_posts = invoke_command_json(
        &state,
        "post_list_by_source",
        json!({ "source_id": source_id, "before": null }),
    )
    .await
    .expect("post_list_by_source");
    let items = scanned_posts["items"].as_array().unwrap();
    assert!(items.iter().any(|item| item["id"] == json!(post_id)));
    assert!(items
        .iter()
        .all(|item| item["source_id"] == json!(source_id)));
    assert!(scanned_posts["next_cursor"].is_null());

    let searched_posts = invoke_command_json(
        &state,
        "post_search",
        json!({ "query": "Cầu Giấy", "source_id": null, "limit": 30 }),
    )
    .await
    .expect("post_search");
    assert!(!searched_posts.as_array().unwrap().is_empty());

    let rejected_evals = invoke_command_json(
        &state,
        "evaluation_list_rejected",
        json!({ "radar_id": radar_id, "limit": 30 }),
    )
    .await
    .expect("evaluation_list_rejected");
    assert!(!rejected_evals.as_array().unwrap().is_empty());

    // Raw post browser: filters, keyset cursor, detail, manual content purge.
    let spam_post_id = rejected_evals[0]["post_id"]
        .as_str()
        .expect("rejected post id")
        .to_string();
    let browse_all = invoke_command_json(
        &state,
        "post_browse",
        json!({ "query": { "source_ids": [source_id], "since": now_ms - 3_600_000, "limit": 1 } }),
    )
    .await
    .expect("post_browse first page");
    assert_eq!(browse_all["items"].as_array().unwrap().len(), 1);
    assert_eq!(browse_all["total_capped"], json!(2));
    assert_eq!(browse_all["total_is_capped"], json!(false));
    let cursor = browse_all["next_cursor"].clone();
    assert!(cursor["at"].is_i64() && cursor["id"].is_string());
    let browse_next = invoke_command_json(
        &state,
        "post_browse",
        json!({ "query": { "source_ids": [source_id], "limit": 1, "cursor": cursor } }),
    )
    .await
    .expect("post_browse second page");
    assert_eq!(browse_next["items"].as_array().unwrap().len(), 1);
    assert_ne!(browse_next["items"][0]["id"], browse_all["items"][0]["id"]);
    assert!(browse_next["next_cursor"].is_null());

    let browse_lead = invoke_command_json(
        &state,
        "post_browse",
        json!({ "query": { "status": "lead", "radar_id": radar_id } }),
    )
    .await
    .expect("post_browse lead");
    let lead_rows = browse_lead["items"].as_array().unwrap();
    assert_eq!(lead_rows.len(), 1);
    assert_eq!(lead_rows[0]["id"], json!(post_id));
    assert_eq!(lead_rows[0]["status"], json!("lead"));
    assert_eq!(lead_rows[0]["lead_ids"], json!([lead_id]));
    assert_eq!(
        lead_rows[0]["source_name"],
        json!("Thuê Nhà Căn Hộ Cầu Giấy Hà Nội")
    );
    assert_eq!(lead_rows[0]["text_truncated"], json!(false));
    assert_eq!(lead_rows[0]["attachment_count"], json!(0));

    let browse_rejected = invoke_command_json(
        &state,
        "post_browse",
        json!({ "query": { "status": "rejected", "search": "hoa hong", "truncated_only": false } }),
    )
    .await
    .expect("post_browse rejected search");
    let rejected_rows = browse_rejected["items"].as_array().unwrap();
    assert_eq!(rejected_rows.len(), 1);
    assert_eq!(rejected_rows[0]["id"], json!(spam_post_id));
    assert_eq!(rejected_rows[0]["status"], json!("rejected"));
    assert!(!rejected_rows[0]["reject_reasons"]
        .as_array()
        .unwrap()
        .is_empty());

    let bad_limit =
        invoke_command_json(&state, "post_browse", json!({ "query": { "limit": 101 } }))
            .await
            .expect_err("post_browse limit over 100");
    assert_eq!(bad_limit.code(), "validation_error");

    let spam_detail = invoke_command_json(&state, "post_detail", json!({ "id": spam_post_id }))
        .await
        .expect("post_detail");
    assert_eq!(spam_detail["post"]["id"], json!(spam_post_id));
    assert_eq!(spam_detail["status"], json!("rejected"));
    assert_eq!(spam_detail["cluster_size"], json!(1));
    assert_eq!(spam_detail["evaluations"][0]["radar_id"], json!(radar_id));
    assert_eq!(spam_detail["evaluations"][0]["state"], json!("done"));
    assert_eq!(spam_detail["evaluations"][0]["verdict"], json!("no_match"));
    assert!(spam_detail["evaluations"][0]["reject_reason"].is_string());
    assert!(spam_detail["leads"].as_array().unwrap().is_empty());
    assert_eq!(spam_detail["watching_radars"][0]["id"], json!(radar_id));
    assert_eq!(spam_detail["watching_radars"][0]["status"], json!("active"));
    let lead_post_detail = invoke_command_json(&state, "post_detail", json!({ "id": post_id }))
        .await
        .expect("post_detail lead post");
    assert_eq!(lead_post_detail["status"], json!("lead"));
    assert_eq!(lead_post_detail["leads"][0]["lead_id"], json!(lead_id));
    assert_eq!(
        lead_post_detail["evaluations"][0]["lead_id"],
        json!(lead_id)
    );

    let purged = invoke_command_json(
        &state,
        "post_purge_content",
        json!({ "post_ids": [post_id, spam_post_id, "missing-post"] }),
    )
    .await
    .expect("post_purge_content");
    assert_eq!(
        purged,
        json!({
            "purged": 1,
            "skipped_with_lead": 1,
            "skipped_pending_ai": 0,
            "already_purged_or_missing": 1
        })
    );
    let purged_detail = invoke_command_json(&state, "post_detail", json!({ "id": spam_post_id }))
        .await
        .expect("post_detail purged");
    assert!(purged_detail["post"]["text"].is_null());
    assert!(purged_detail["post"]["purged_at"].is_i64());
    let empty_purge = invoke_command_json(&state, "post_purge_content", json!({ "post_ids": [] }))
        .await
        .expect_err("post_purge_content needs ids");
    assert_eq!(empty_purge.code(), "validation_error");

    let source_purged = invoke_command_json(
        &state,
        "source_purge_content",
        json!({ "source_id": source_id }),
    )
    .await
    .expect("source_purge_content");
    assert_eq!(source_purged["purged"], json!(0));
    assert_eq!(source_purged["skipped_with_lead"], json!(1));
    let after_purge = invoke_command_json(
        &state,
        "post_browse",
        json!({ "query": { "source_ids": [source_id] } }),
    )
    .await
    .expect("post_browse after purge");
    assert_eq!(after_purge["items"].as_array().unwrap().len(), 1);
    assert_eq!(after_purge["items"][0]["id"], json!(post_id));
    let missing_source = invoke_command_json(
        &state,
        "source_purge_content",
        json!({ "source_id": "missing-source" }),
    )
    .await
    .expect_err("source_purge_content unknown source");
    assert_eq!(missing_source.code(), "not_found");

    let contacts = invoke_command_json(
        &state,
        "contact_list",
        json!({ "search": "+84912", "limit": 100 }),
    )
    .await
    .expect("contact_list");
    let contact_id = contacts[0]["id"].as_str().expect("contact id").to_string();

    let contact_detail = invoke_command_json(&state, "contact_get", json!({ "id": contact_id }))
        .await
        .expect("contact_get");
    assert_eq!(contact_detail["contact"]["id"], json!(contact_id));

    let noted_contact = invoke_command_json(
        &state,
        "contact_note",
        json!({ "id": contact_id, "note": "Khách thiện chí, tài chính tốt" }),
    )
    .await
    .expect("contact_note");
    assert_eq!(
        noted_contact["note"],
        json!("Khách thiện chí, tài chính tốt")
    );

    let blocked_contact = invoke_command_json(
        &state,
        "contact_block",
        json!({ "id": contact_id, "reason": "test_block", "radar_id": radar_id }),
    )
    .await
    .expect("contact_block");
    assert!(!blocked_contact["blocked_entries"]
        .as_array()
        .unwrap()
        .is_empty());

    let added_blk = invoke_command_json(
        &state,
        "blocklist_add",
        json!({
            "kind": "keyword",
            "value": "tuyển cộng tác viên",
            "reason": "lọc spam tuyển dụng",
            "radar_id": null
        }),
    )
    .await
    .expect("blocklist_add");
    let blk_id = added_blk["id"].as_str().unwrap().to_string();

    let blk_list = invoke_command_json(&state, "blocklist_list", json!({ "radar_id": null }))
        .await
        .expect("blocklist_list");
    assert!(!blk_list.as_array().unwrap().is_empty());

    let blk_removed = invoke_command_json(&state, "blocklist_remove", json!({ "id": blk_id }))
        .await
        .expect("blocklist_remove");
    assert_eq!(blk_removed["removed"], json!(true));

    // ------------------------------------------------------------------------
    // 8. Personal vs Pro License Enforcement, CSV/XLSX Export, Telegram, Webhooks, Compile
    // ------------------------------------------------------------------------
    let csv_export = invoke_command_json(
        &state,
        "lead_export",
        json!({
            "input": {
                "query": { "radar_id": radar_id, "include_weak": true },
                "format": "csv",
                "include_post_text": true
            }
        }),
    )
    .await
    .expect("CSV export allowed on Personal plan");
    assert_eq!(csv_export["row_count"], json!(1));
    assert!(std::path::Path::new(csv_export["path"].as_str().unwrap()).is_file());

    let xlsx_personal_err = invoke_command_json(
        &state,
        "lead_export",
        json!({
            "input": {
                "query": { "radar_id": radar_id, "include_weak": true },
                "format": "xlsx",
                "include_post_text": false
            }
        }),
    )
    .await
    .expect_err("Personal plan must block XLSX export");
    assert_eq!(xlsx_personal_err.code(), "license_limit_exceeded");

    let initial_lic = invoke_command_json(&state, "license_get", json!({}))
        .await
        .expect("license_get");
    assert_eq!(initial_lic["plan"], json!("personal"));

    let pro_token = signer
        .sign(&LicensePayload {
            plan: PlanTier::Pro,
            licensee: "Công ty BĐS Minh Anh".to_string(),
            issued_at: now_ms - 86_400_000,
            expires_at: None,
        })
        .expect("sign pro token");
    let upgraded_lic =
        invoke_command_json(&state, "license_set", json!({ "license_key": pro_token }))
            .await
            .expect("license_set Pro");
    assert_eq!(upgraded_lic["plan"], json!("pro"));
    assert_eq!(upgraded_lic["is_valid"], json!(true));

    let xlsx_export = invoke_command_json(
        &state,
        "lead_export",
        json!({
            "input": {
                "query": { "radar_id": radar_id, "include_weak": true },
                "format": "xlsx",
                "include_post_text": false
            }
        }),
    )
    .await
    .expect("XLSX export allowed on Pro plan");
    assert_eq!(xlsx_export["row_count"], json!(1));
    assert!(std::path::Path::new(xlsx_export["path"].as_str().unwrap()).is_file());

    let compile_res = invoke_command_json(
        &state,
        "ruleset_compile_now",
        json!({ "radar_id": radar_id }),
    )
    .await
    .expect("ruleset_compile_now on Pro");
    assert!(compile_res["job_id"].as_str().is_some());

    let secret_tg_token = "123456:AAFakeSecretBotTokenDoNotLeak999";
    let tg_setup = invoke_command_json(
        &state,
        "telegram_set_token",
        json!({ "token": secret_tg_token }),
    )
    .await
    .expect("telegram_set_token");
    assert_eq!(tg_setup["bot_username"], json!("DealSonarTestBot"));

    state
        .core()
        .tick_workers_now()
        .await
        .expect("poll telegram /start");

    let channels = invoke_command_json(&state, "channel_list", json!({}))
        .await
        .expect("channel_list");
    assert_eq!(channels.as_array().unwrap().len(), 1);

    let tg_test = invoke_command_json(&state, "telegram_test", json!({ "channel_id": null }))
        .await
        .expect("telegram_test");
    assert_eq!(tg_test["ok"], json!(true));

    let summary_test = invoke_command_json(&state, "daily_summary_send_test", json!({}))
        .await
        .expect("daily_summary_send_test");
    assert_eq!(summary_test["ok"], json!(true));

    let secret_wh = "whsec_TopSecretHmacKey987654";
    let wh_ch = invoke_command_json(
        &state,
        "webhook_add",
        json!({
            "name": "CRM Webhook",
            "url": "https://crm.example.com/hooks/dealsonar",
            "secret": secret_wh
        }),
    )
    .await
    .expect("webhook_add");
    let wh_id = wh_ch["id"].as_str().unwrap().to_string();

    // ------------------------------------------------------------------------
    // 9. Health, Stats, Safe Permalink Opener, Diagnostics Redaction & Data Lifecycle
    // ------------------------------------------------------------------------
    let stats = invoke_command_json(
        &state,
        "radar_stats",
        json!({ "radar_id": radar_id, "days": 7 }),
    )
    .await
    .expect("radar_stats");
    assert!(stats["leads_created"].as_i64().unwrap() >= 1);

    let health = invoke_command_json(&state, "health_get", json!({}))
        .await
        .expect("health_get");
    assert_eq!(health["extension_connected"], json!(true));
    assert!(
        health.get("absence").is_none(),
        "no absence notice without a missed stretch"
    );

    // Closing the absence notice returns the refreshed health (an unknown id changes nothing).
    let after_dismiss =
        invoke_command_json(&state, "absence_dismiss", json!({ "id": "absence-none" }))
            .await
            .expect("absence_dismiss");
    assert_eq!(after_dismiss["extension_connected"], json!(true));

    // The first-run journey keeps install time apart from Radar creation and activation.
    let journey = invoke_command_json(&state, "first_news_status", json!({}))
        .await
        .expect("first_news_status");
    assert_eq!(journey["installed_at_estimated"], json!(false));
    let at = |key: &str| journey[key].as_i64().unwrap();
    assert!(at("first_radar_activated_at") >= at("first_radar_created_at"));
    assert!(at("installed_at") <= at("first_radar_created_at"));
    assert!(at("leads_total") >= 1);

    // The account-safety log is reachable from the desktop command layer.
    let safety = invoke_command_json(&state, "account_safety_report", json!({ "days": 30 }))
        .await
        .expect("account_safety_report");
    assert_eq!(safety["window_days"], json!(30));
    assert_eq!(safety["crawl_policy"]["group_interval_minutes"], json!(15));
    assert!(safety["incidents"].is_array());
    assert!(safety["active_days"].is_array());
    let paused_health = state.core().toggle_crawl_paused().expect("pause crawl");
    assert!(paused_health.crawl_paused);
    let resumed_health = state.core().toggle_crawl_paused().expect("resume crawl");
    assert!(!resumed_health.crawl_paused);

    let crawl_runs = invoke_command_json(
        &state,
        "crawl_run_list",
        json!({ "source_id": null, "limit": 50 }),
    )
    .await
    .expect("crawl_run_list");
    assert!(crawl_runs.is_array());

    let ai_usage = invoke_command_json(&state, "ai_usage_get", json!({ "days": 7 }))
        .await
        .expect("ai_usage_get");
    assert!(ai_usage["total_calls"].as_i64().unwrap() >= 0);

    let safe_open = invoke_command_json(
        &state,
        "open_external_url",
        json!({ "url": "https://www.facebook.com/groups/fb_group_cau_giay_01/posts/101/" }),
    )
    .await
    .expect("safe facebook url allowed");
    assert_eq!(safe_open["opened"], json!(true));

    let blocked_open = invoke_command_json(
        &state,
        "open_external_url",
        json!({ "url": "https://www.facebook.com.attacker.evil/phish" }),
    )
    .await
    .expect_err("non-facebook origin must be rejected");
    assert_eq!(blocked_open.code(), "blocked_external_url");

    let diag = invoke_command_json(&state, "diagnostic_bundle_create", json!({}))
        .await
        .expect("diagnostic_bundle_create");
    let diag_file = fs::File::open(diag["path"].as_str().unwrap()).expect("open diag zip");
    let mut archive = zip::ZipArchive::new(diag_file).expect("read zip");
    assert!(!archive.is_empty());
    for idx in 0..archive.len() {
        let mut entry = archive.by_index(idx).unwrap();
        let mut text = String::new();
        let _ = entry.read_to_string(&mut text);
        assert!(
            !text.contains(secret_tg_token),
            "diagnostic bundle must never leak Telegram bot token"
        );
        assert!(
            !text.contains(secret_wh),
            "diagnostic bundle must never leak webhook secret"
        );
        assert!(
            !text.contains("0912345678"),
            "diagnostic bundle must never leak post phone/text"
        );
    }

    let ch_removed = invoke_command_json(&state, "channel_remove", json!({ "id": wh_id }))
        .await
        .expect("channel_remove");
    assert_eq!(ch_removed["removed"], json!(true));

    let backup = invoke_command_json(&state, "data_backup", json!({}))
        .await
        .expect("data_backup");
    assert!(std::path::Path::new(backup["path"].as_str().unwrap()).is_file());

    let restore = invoke_command_json(
        &state,
        "workspace_action",
        json!({"action":"restore","input":{"path":backup["path"],"confirm":"KHOI PHUC"}}),
    )
    .await
    .expect("stage restore through UI command");
    assert_eq!(restore["restart_required"], json!(true));
    let listed = invoke_command_json(
        &state,
        "workspace_action",
        json!({"action":"backups","input":{}}),
    )
    .await
    .unwrap();
    assert_eq!(listed["pending"], json!(true));
    invoke_command_json(
        &state,
        "workspace_action",
        json!({"action":"restore_cancel","input":{}}),
    )
    .await
    .expect("cancel staged restore");
    let listed = invoke_command_json(
        &state,
        "workspace_action",
        json!({"action":"backups","input":{}}),
    )
    .await
    .unwrap();
    assert_eq!(listed["pending"], json!(false));

    let purge = invoke_command_json(
        &state,
        "data_purge",
        json!({ "unmatched_retention_days": 90 }),
    )
    .await
    .expect("data_purge");
    assert!(purge["posts_purged"].is_number());

    let purge_preview = invoke_command_json(
        &state,
        "data_purge_preview",
        json!({ "unmatched_retention_days": 30 }),
    )
    .await
    .expect("data_purge_preview");
    assert_eq!(purge_preview["retention_days"], json!(30));
    assert!(purge_preview["posts_to_purge"].is_number());
    let default_preview = invoke_command_json(&state, "data_purge_preview", json!({}))
        .await
        .expect("data_purge_preview uses the saved setting");
    assert!(default_preview["retention_days"].is_number());
    for bad_days in [6, 91] {
        let preview_err = invoke_command_json(
            &state,
            "data_purge_preview",
            json!({ "unmatched_retention_days": bad_days }),
        )
        .await
        .expect_err("data_purge_preview must reject retention outside 7..=90");
        assert_eq!(preview_err.code(), "validation_error");
        let purge_err = invoke_command_json(
            &state,
            "data_purge",
            json!({ "unmatched_retention_days": bad_days }),
        )
        .await
        .expect_err("data_purge must reject retention outside 7..=90");
        assert_eq!(purge_err.code(), "validation_error");
    }

    let storage = invoke_command_json(&state, "data_storage_stats", json!({}))
        .await
        .expect("data_storage_stats");
    for key in [
        "retained_posts",
        "purged_posts",
        "posts_with_lead",
        "db_size_bytes",
        "unmatched_retention_days",
    ] {
        assert!(
            storage[key].is_number(),
            "data_storage_stats.{key} must be a number"
        );
    }
    assert!(storage["db_size_bytes"].as_i64().unwrap_or(0) > 0);
    assert!(
        storage["oldest_retained_captured_at"].is_null()
            || storage["oldest_retained_captured_at"].is_number()
    );

    // Shut down instance 1 and verify startup auto-refresh of `com.dealsonar.host.json` when binary moves (`bin_v1` -> `bin_v2`)!
    drop(ipc_client);
    state.shutdown().await.expect("graceful shutdown v1");

    let cfg_v2 = CoreConfig {
        native_host_binary_path: Some(bin_v2.clone()),
        ..cfg.clone()
    };
    let state_v2 = DesktopState::open_for_test(cfg_v2, None, None).expect("open state_v2");
    let manifest_raw_v2 = fs::read_to_string(&manifest_path).expect("read manifest v2");
    assert_eq!(
        manifest_host_path(&manifest_raw_v2),
        bin_v2.to_string_lossy(),
        "DesktopState startup must auto-refresh Chrome Native Host manifest when binary path changes"
    );
    assert!(
        manifest_raw_v2.contains(ext_id),
        "DesktopState startup must preserve paired Chrome extension ID"
    );

    let bad_del = invoke_command_json(
        &state_v2,
        "data_delete_all",
        json!({ "confirm_phrase": "DELETE" }),
    )
    .await
    .expect_err("wrong confirmation phrase must fail");
    assert_eq!(bad_del.code(), "validation_error");

    let ok_del = invoke_command_json(
        &state_v2,
        "data_delete_all",
        json!({ "confirm_phrase": "XOA TOAN BO" }),
    )
    .await
    .expect("data_delete_all with exact UI phrase 'XOA TOAN BO'");
    assert_eq!(ok_del["deleted"], json!(true));

    let radars_after_wipe = invoke_command_json(&state_v2, "radar_list", json!({}))
        .await
        .expect("radar_list after wipe");
    assert!(radars_after_wipe.as_array().unwrap().is_empty());

    let ok_del_legacy = invoke_command_json(
        &state_v2,
        "data_delete_all",
        json!({ "confirm_phrase": "XÓA TẤT CẢ" }),
    )
    .await
    .expect("data_delete_all also accepts 'XÓA TẤT CẢ'");
    assert_eq!(ok_del_legacy["deleted"], json!(true));

    state_v2.shutdown().await.expect("graceful shutdown v2");
    tg_server.abort();
    let _ = CoreEvent::JobFailed(dealsonar_core::dto::JobFailedEvent {
        job_id: "0".into(),
        kind: "noop".into(),
        error: String::new(),
        failed_at: 0,
    });
}
