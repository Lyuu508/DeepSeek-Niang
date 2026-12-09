//! All network tests use a real loopback HTTP server and explicitly synthetic credentials/data.
use crate::{
    deepseek::{DeepSeekClient, OFFICIAL_ENDPOINT, request_body},
    service::{ChatEvent, ChatService, Observer},
    sse::SseDecoder,
};
use companion_core::{
    chat::{ChatMessage, ChatSettings, PromptMessage, StartChat},
    storage::Store,
};
use companion_secrets::{Secret, SecretStore, VaultError};
use serde_json::{Value, json};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::mpsc,
    task::JoinHandle,
};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

const FIXTURE_KEY: &str = "fixture-only-no-real-api-secret-123456";
#[derive(Clone)]
struct Plan {
    status: u16,
    extra: String,
    body: Vec<u8>,
    stall: bool,
}
#[derive(Clone)]
struct Request {
    headers: String,
    body: Value,
    raw: Vec<u8>,
}
fn sse(content: &str, done: bool) -> Vec<u8> {
    let mut bytes=format!(": keepalive\r\n\r\ndata: {}\r\n\r\n",json!({"choices":[{"index":0,"delta":{"role":"assistant","content":content},"finish_reason":null}],"usage":null})).into_bytes();
    if done {
        bytes.extend_from_slice(format!("data: {}\n\ndata: [DONE]\n\n",json!({"choices":[{"index":0,"delta":{},"finish_reason":"stop"}],"usage":{"prompt_tokens":9,"completion_tokens":3,"total_tokens":12}})).as_bytes());
    }
    bytes
}
fn success(text: &str) -> Plan {
    Plan {
        status: 200,
        extra: "Content-Type: text/event-stream\r\n".into(),
        body: sse(text, true),
        stall: false,
    }
}
async fn read_request(socket: &mut TcpStream) -> Request {
    let mut bytes = Vec::new();
    let mut buffer = [0; 4096];
    let head = loop {
        let count = socket.read(&mut buffer).await.unwrap();
        assert!(count > 0);
        bytes.extend_from_slice(&buffer[..count]);
        if let Some(i) = bytes.windows(4).position(|v| v == b"\r\n\r\n") {
            break i + 4;
        }
        assert!(bytes.len() < 262_144);
    };
    let headers = String::from_utf8(bytes[..head].to_vec()).unwrap();
    let length: usize = headers
        .lines()
        .find_map(|l| {
            l.split_once(':')
                .filter(|(k, _)| k.eq_ignore_ascii_case("content-length"))
                .map(|(_, v)| v.trim().parse().unwrap())
        })
        .unwrap_or_default();
    while bytes.len() < head + length {
        let n = socket.read(&mut buffer).await.unwrap();
        assert!(n > 0);
        bytes.extend_from_slice(&buffer[..n]);
    }
    let raw = bytes[head..head + length].to_vec();
    let body = serde_json::from_slice(&raw).unwrap_or(Value::Null);
    Request { headers, body, raw }
}
async fn server(plans: Vec<Plan>) -> (String, Arc<Mutex<Vec<Request>>>, JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}/chat/completions", listener.local_addr().unwrap());
    let requests = Arc::new(Mutex::new(Vec::new()));
    let output = requests.clone();
    let task = tokio::spawn(async move {
        for plan in plans {
            let (mut socket, _) = listener.accept().await.unwrap();
            let request = read_request(&mut socket).await;
            output.lock().unwrap().push(request);
            let head = format!(
                "HTTP/1.1 {} Fixture\r\nConnection: close\r\n{}\r\n",
                plan.status, plan.extra
            );
            socket.write_all(head.as_bytes()).await.unwrap();
            for part in plan.body.chunks(3) {
                if socket.write_all(part).await.is_err() {
                    break;
                }
            }
            if plan.stall {
                tokio::time::sleep(Duration::from_secs(60)).await;
            }
        }
    });
    (endpoint, requests, task)
}
fn turns() -> Vec<PromptMessage> {
    vec![
        PromptMessage {
            role: "system".into(),
            content: "明确的测试人设".into(),
        },
        PromptMessage {
            role: "user".into(),
            content: "中文测试消息".into(),
        },
    ]
}
fn secret() -> Secret {
    Secret::new(FIXTURE_KEY.into()).unwrap()
}

fn json_response(value: Value) -> Plan {
    Plan {
        status: 200,
        extra: "Content-Type: application/json\r\n".to_owned(),
        body: value.to_string().into_bytes(),
        stall: false,
    }
}

#[tokio::test]
async fn only_approved_media_reaches_flash_and_retry_keeps_the_timed_frames() {
    use companion_core::chat_images::{ChatImage, VisualTurn};

    let (endpoint, requests, task) = server(vec![
        success("文字回复"),
        success("抽样画面回复"),
        success("重新识别抽样画面"),
    ])
    .await;
    let (service, _) = service(endpoint);
    let persona = service.store.lock().unwrap().personas().unwrap().remove(0);
    let thread = &persona.main_conversation_id;
    let (observe, mut rx) = observer();
    let gallery = [ChatImage {
        name: "本机附件.jpg".into(),
        jpeg: "/9j/2Q==".into(),
    }];
    service
        .start_with_images(input(thread, "仅本机保存"), observe.clone(), &gallery)
        .unwrap();
    assert_eq!(final_event(&mut rx).await.state, "complete");
    idle(&service).await;
    let media = VisualTurn::Video {
        duration_ms: 4000,
        times_ms: vec![1500],
    };
    let prepared = service
        .start_with_vision(
            input(thread, "第二秒看到什么？"),
            &persona.id,
            observe.clone(),
            &gallery,
            &media,
        )
        .unwrap();
    assert_eq!(final_event(&mut rx).await.content, "抽样画面回复");
    idle(&service).await;
    service
        .start(
            StartChat {
                request_id: Uuid::new_v4().to_string(),
                conversation_id: thread.clone(),
                text: None,
                regenerate_user_id: Some(prepared.user_message_id),
            },
            observe,
        )
        .unwrap();
    assert_eq!(final_event(&mut rx).await.content, "重新识别抽样画面");
    task.await.unwrap();
    let captured = requests.lock().unwrap();
    assert!(!captured[0].body.to_string().contains("/9j/2Q=="));
    for call in &captured[1..] {
        assert_eq!(call.body["model"], "deepseek-flash");
        let messages = call.body["messages"].as_array().unwrap();
        assert!(
            messages[..messages.len() - 1]
                .iter()
                .all(|message| message["content"].is_string())
        );
        let parts = messages.last().unwrap()["content"].as_array().unwrap();
        assert!(
            parts[0]["text"]
                .as_str()
                .unwrap()
                .contains("第二秒看到什么")
        );
        assert!(parts[2]["text"].as_str().unwrap().contains("1.50"));
        assert_eq!(
            parts[3]["image_url"]["url"],
            "data:image/jpeg;base64,/9j/2Q=="
        );
    }
}

#[tokio::test]
async fn image_generation_sends_a_prompt_and_saves_the_image_in_the_same_turn() {
    let (endpoint, requests, task) = server(vec![success("ocean, blue sky, watercolor")]).await;
    let (service, _) = service(endpoint);
    let persona = service.store.lock().unwrap().personas().unwrap().remove(0);
    let thread = &persona.main_conversation_id;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let generator = crate::comfy::Settings {
        endpoint: format!("http://{}", listener.local_addr().unwrap()),
        checkpoint: "fixture.safetensors".into(),
    };
    let image = b"\xff\xd8\xfffixture-image\xff\xd9";
    let worker = tokio::spawn(async move {
        let id = Uuid::new_v4().to_string();
        let (mut socket, _) = listener.accept().await.unwrap();
        let request = read_request(&mut socket).await;
        assert!(request.headers.starts_with("POST /prompt HTTP/1.1"));
        assert!(
            !request
                .headers
                .to_ascii_lowercase()
                .contains("authorization:")
        );
        let graph = &request.body["prompt"];
        assert_eq!(graph["2"]["inputs"]["text"], "ocean, blue sky, watercolor");
        assert_eq!(graph["4"]["inputs"]["batch_size"], 1);
        let prefix = graph["7"]["inputs"]["filename_prefix"].as_str().unwrap();
        let filename = format!("{prefix}_00001_.png");
        write_fixture_body(socket, json!({"prompt_id":id}).to_string().as_bytes()).await;
        let (mut socket, _) = listener.accept().await.unwrap();
        let request = read_request(&mut socket).await;
        assert!(
            request
                .headers
                .starts_with(&format!("GET /history/{id} HTTP/1.1"))
        );
        let history = json!({id:{"outputs":{"7":{"images":[{"filename":filename,"type":"output","subfolder":""}]}}}});
        write_fixture_body(socket, history.to_string().as_bytes()).await;
        let (mut socket, _) = listener.accept().await.unwrap();
        let request = read_request(&mut socket).await;
        assert!(request.headers.starts_with(&format!(
            "GET /view?filename={filename}&type=output&preview=jpeg%3B68 HTTP/1.1"
        )));
        write_fixture_body(socket, image).await;
    });
    let (observe, mut rx) = observer();
    let prepared = service
        .start_image_generation(input(thread, "画一幅海景"), &persona.id, observe, generator)
        .unwrap();
    let finished = final_event(&mut rx).await;
    assert_eq!(finished.id, prepared.assistant_id);
    assert_eq!(finished.finish_reason.as_deref(), Some("image"));
    assert_eq!(finished.state, "complete");
    worker.await.unwrap();
    task.await.unwrap();
    let store = service.store.lock().unwrap();
    assert_eq!(
        store
            .local_chat_image(thread, &finished.id)
            .unwrap()
            .unwrap()
            .jpeg_bytes()
            .unwrap(),
        image
    );
    assert_eq!(store.usage_summary().unwrap().measured_requests, 1);
    let captured = requests.lock().unwrap();
    assert_eq!(captured[0].body["messages"].as_array().unwrap().len(), 2);
    assert_eq!(captured[0].body["messages"][1]["content"], "画一幅海景");
}

async fn write_fixture_body(mut socket: TcpStream, body: &[u8]) {
    socket
        .write_all(
            format!(
                "HTTP/1.1 200 Fixture\r\nConnection: close\r\nContent-Length: {}\r\n\r\n",
                body.len()
            )
            .as_bytes(),
        )
        .await
        .unwrap();
    socket.write_all(body).await.unwrap();
}

#[tokio::test]
async fn approved_gallery_sends_actual_picture_bytes_to_vision_only() {
    use crate::video_cloud::QwenClient;
    use base64::{Engine, engine::general_purpose::STANDARD};
    use companion_core::chat_images::ChatImage;
    let policy = json!({"data":{
        "upload_host":"https://fixture.oss-cn-hangzhou.aliyuncs.com",
        "upload_dir":"fixture/images","policy":"fixture","oss_access_key_id":"fixture",
        "signature":"fixture","x_oss_object_acl":"private","x_oss_forbid_overwrite":"true"
    }});
    let response = json!({"output":{"choices":[{"finish_reason":"stop","message":{"content":[
        {"text":"两张图上分别有蓝色和粉色的图形。"}
    ]}}]}});
    let (base, api_calls, api_task) =
        server(vec![json_response(policy), json_response(response)]).await;
    let (upload, uploads, upload_task) =
        server(vec![json_response(json!({})), json_response(json!({}))]).await;
    let client = QwenClient::fixture(
        base.trim_end_matches("/chat/completions").to_owned(),
        &upload,
    );
    let first = b"\xff\xd8\xffgallery-blue\xff\xd9";
    let second = b"\xff\xd8\xffgallery-pink\xff\xd9";
    let images = [first.as_slice(), second.as_slice()].map(|value| ChatImage {
        name: "fixture.jpg".into(),
        jpeg: STANDARD.encode(value),
    });
    assert_eq!(
        client.describe_chat_images(&secret(), &[], "").await,
        Err("CHAT_IMAGE_INVALID")
    );
    let result = client
        .describe_chat_images(&secret(), &images, "它们是什么颜色？")
        .await
        .unwrap();
    assert!(result.contains("粉色"));
    api_task.await.unwrap();
    upload_task.await.unwrap();
    let uploads = uploads.lock().unwrap();
    for (index, expected) in [first.as_slice(), second.as_slice()]
        .into_iter()
        .enumerate()
    {
        assert!(
            uploads[index]
                .raw
                .windows(expected.len())
                .any(|part| part == expected)
        );
        assert!(
            !uploads[index]
                .headers
                .to_ascii_lowercase()
                .contains("authorization:")
        );
    }
    let api_calls = api_calls.lock().unwrap();
    let content = api_calls[1].body["input"]["messages"][0]["content"]
        .as_array()
        .unwrap();
    assert_eq!(content.len(), 3);
    assert!(content[..2].iter().all(|value| {
        value["image"]
            .as_str()
            .unwrap()
            .starts_with("oss://fixture/images/")
    }));
    assert!(
        content[2]["text"]
            .as_str()
            .unwrap()
            .contains("它们是什么颜色")
    );
}

#[tokio::test]
async fn video_cloud_sends_visual_input_only_to_qwen_and_retries_the_deepseek_answer_only() {
    use crate::video_cloud::{self, QwenClient, VideoInput, VideoRecord};
    use base64::{Engine, engine::general_purpose::STANDARD};
    let observations = json!({"observations":[{"at_ms":650,"scene":"蓝色方块向右移动","objects":["方块"],"action":"向右移动","text":""}],"limitations":"仅有画面"});
    let success_evidence = json!({"output":{"choices":[{"finish_reason":"stop","message":{"content":[{"text":observations.to_string()}]}}]}});
    let upload_policy = json!({"data":{
        "upload_host":"https://fixture.oss-cn-hangzhou.aliyuncs.com", "upload_dir":"fixture/dir", "policy":"fake-policy",
        "oss_access_key_id":"fake-oss-id","signature":"fake-oss-signature","x_oss_object_acl":"private","x_oss_forbid_overwrite":"true"
    }});
    let (qwen_endpoint, qwen_requests, qwen_task) = server(vec![
        json_response(upload_policy),
        json_response(success_evidence),
    ])
    .await;
    let (upload_endpoint, upload_requests, upload_task) =
        server(vec![json_response(json!({}))]).await;
    let fail = Plan {
        status: 503,
        extra: String::new(),
        body: Vec::new(),
        stall: false,
    };
    let (deepseek_endpoint, deepseek_requests, deepseek_task) =
        server(vec![fail, success("在 0.6 秒附近，蓝色方块向右移动。")]).await;
    let deepseek = DeepSeekClient::fixture(deepseek_endpoint, Duration::from_secs(5));
    let qwen = QwenClient::fixture(
        qwen_endpoint
            .trim_end_matches("/chat/completions")
            .to_owned(),
        &upload_endpoint,
    );
    let qwen_key = Secret::new("fixture-qwen-only-synthetic-not-a-real-key".into()).unwrap();
    let settings = ChatSettings::default();
    let question = "视频中的方块做了什么？";
    let plan = video_cloud::plan(question, 2000).unwrap();
    assert_eq!((plan.start_ms, plan.end_ms), (0, 2000));
    let mut record = VideoRecord {
        id: "fixture-record".into(),
        question: question.into(),
        duration_ms: 2000,
        plan,
        evidence: None,
        evidence_at_ms: None,
        answer: None,
    };
    assert!(
        video_cloud::answer(&deepseek, &secret(), &settings, &record, Vec::new())
            .await
            .is_err()
    );
    let mp4 = STANDARD.encode(b"\0\0\0\x18ftypisomsynthetic-clip");
    record.evidence = Some(
        qwen.recognize(&qwen_key, &record, VideoInput::Clip { mp4 })
            .await
            .unwrap(),
    );
    assert_eq!(record.evidence.as_ref().unwrap().observations[0].at_ms, 650);
    assert!(
        video_cloud::answer(&deepseek, &secret(), &settings, &record, Vec::new())
            .await
            .is_err()
    );
    assert!(
        video_cloud::answer(&deepseek, &secret(), &settings, &record, Vec::new())
            .await
            .unwrap()
            .contains("蓝色方块")
    );
    upload_task.await.unwrap();
    qwen_task.await.unwrap();
    deepseek_task.await.unwrap();
    let qwen_calls = qwen_requests.lock().unwrap();
    assert_eq!(qwen_calls.len(), 2);
    assert!(
        qwen_calls[0]
            .headers
            .starts_with("GET /uploads?action=getPolicy&model=")
    );
    assert!(
        qwen_calls[1]
            .headers
            .to_lowercase()
            .contains("x-dashscope-ossresourceresolve: enable")
    );
    for call in qwen_calls.iter() {
        assert!(call.headers.contains(qwen_key.expose()));
        assert!(!call.headers.contains(FIXTURE_KEY));
        assert!(!call.body.to_string().contains(question));
    }
    let upload_calls = upload_requests.lock().unwrap();
    assert!(
        !upload_calls[0]
            .headers
            .to_lowercase()
            .contains("authorization:")
    );
    assert!(
        upload_calls[0]
            .raw
            .windows(14)
            .any(|bytes| bytes == b"synthetic-clip")
    );
    let calls = deepseek_requests.lock().unwrap();
    assert_eq!(calls.len(), 2);
    assert!(calls[0].body.to_string().contains(question));
    assert_eq!(calls[0].body, calls[1].body);
    assert!(calls[1].body.to_string().contains("蓝色方块向右移动"));
    assert!(!calls[1].body.to_string().contains("oss://"));
    assert!(!calls[1].headers.contains(qwen_key.expose()));
}

#[test]
fn sse_parser_handles_every_utf8_split_and_multiline_events() {
    let raw = "data: 中文🌊\r\ndata: 第二行\r\n\r\n: ping\n\ndata: [DONE]\n\n".as_bytes();
    for split in 0..=raw.len() {
        let mut decoder = SseDecoder::default();
        let mut events = decoder.push(&raw[..split]).unwrap();
        events.extend(decoder.push(&raw[split..]).unwrap());
        assert_eq!(events, vec!["中文🌊\n第二行", "[DONE]"]);
    }
    let mut decoder = SseDecoder::default();
    let mut events = Vec::new();
    for byte in raw {
        events.extend(decoder.push(&[*byte]).unwrap());
    }
    assert_eq!(events.len(), 2);
}
#[test]
fn sse_rejects_oversized_or_invalid_utf8_frames() {
    let mut d = SseDecoder::default();
    assert!(d.push(&vec![b'x'; 1_048_577]).is_err());
    let mut d = SseDecoder::default();
    assert!(d.push(b"data: \xff\n\n").is_err());
}
#[test]
fn official_request_is_documented_and_has_no_key_in_json() {
    let body = request_body(&ChatSettings::default(), &turns()).unwrap();
    assert_eq!(
        OFFICIAL_ENDPOINT,
        "https://api.deepseek.com/chat/completions"
    );
    assert_eq!(body["model"], "deepseek-flash");
    assert_eq!(body["stream"], true);
    assert_eq!(body["thinking"]["type"], "disabled");
    assert_eq!(body["stream_options"]["include_usage"], true);
    assert!(!body.to_string().contains(FIXTURE_KEY));
}
#[tokio::test]
async fn real_loopback_http_stream_assembles_chinese_and_measured_usage() {
    let (endpoint, requests, task) = server(vec![success("你好🌊主人")]).await;
    let client = DeepSeekClient::fixture(endpoint, Duration::from_secs(2));
    let mut updates = Vec::new();
    let result = client
        .stream(
            &secret(),
            &ChatSettings::default(),
            &turns(),
            &CancellationToken::new(),
            |s| {
                updates.push(s.to_owned());
                true
            },
        )
        .await;
    assert!(result.error.is_none());
    assert_eq!(result.content, "你好🌊主人");
    assert_eq!(result.usage.unwrap().total_tokens, 12);
    assert_eq!(updates.last().unwrap(), "你好🌊主人");
    task.await.unwrap();
    let rows = requests.lock().unwrap();
    assert!(
        rows[0]
            .headers
            .starts_with("POST /chat/completions HTTP/1.1")
    );
    assert!(
        rows[0]
            .headers
            .to_ascii_lowercase()
            .contains(&format!("authorization: bearer {FIXTURE_KEY}"))
    );
    assert_eq!(rows[0].body["messages"][1]["content"], "中文测试消息");
}
#[tokio::test]
async fn untrusted_http_error_body_cannot_leak_key_or_get_retried() {
    let (endpoint, requests, task) = server(vec![Plan {
        status: 401,
        extra: "Content-Type: application/json\r\n".into(),
        body: format!("invalid key {FIXTURE_KEY}").into_bytes(),
        stall: false,
    }])
    .await;
    let client = DeepSeekClient::fixture(endpoint, Duration::from_secs(1));
    let result = client
        .stream(
            &secret(),
            &ChatSettings::default(),
            &turns(),
            &CancellationToken::new(),
            |_| true,
        )
        .await;
    let error = result.error.unwrap();
    assert_eq!(error.code, "HTTP_401");
    assert!(!format!("{error:?} {error}").contains(FIXTURE_KEY));
    task.await.unwrap();
    assert_eq!(requests.lock().unwrap().len(), 1);
}
#[tokio::test]
async fn explicitly_rejected_429_retries_once_without_duplicate_output() {
    let (endpoint, requests, task) = server(vec![
        Plan {
            status: 429,
            extra: "Retry-After: 0\r\n".into(),
            body: Vec::new(),
            stall: false,
        },
        success("限流后成功"),
    ])
    .await;
    let result = DeepSeekClient::fixture(endpoint, Duration::from_secs(1))
        .stream(
            &secret(),
            &ChatSettings::default(),
            &turns(),
            &CancellationToken::new(),
            |_| true,
        )
        .await;
    assert!(result.error.is_none());
    assert_eq!(result.content, "限流后成功");
    task.await.unwrap();
    assert_eq!(requests.lock().unwrap().len(), 2);
}
#[tokio::test]
async fn cancelled_stream_keeps_partial_content_and_never_waits_for_eof() {
    let mut plan = success("半句");
    plan.body = sse("半句", false);
    plan.stall = true;
    let (endpoint, _, task) = server(vec![plan]).await;
    let client = DeepSeekClient::fixture(endpoint, Duration::from_secs(5));
    let token = CancellationToken::new();
    let cancel = token.clone();
    let result = tokio::time::timeout(
        Duration::from_secs(2),
        client.stream(
            &secret(),
            &ChatSettings::default(),
            &turns(),
            &token,
            move |_| {
                cancel.cancel();
                true
            },
        ),
    )
    .await
    .unwrap();
    assert_eq!(result.content, "半句");
    assert_eq!(result.error.unwrap().code, "CANCELLED");
    task.abort();
}
#[tokio::test]
async fn idle_timeout_and_truncated_stream_are_not_success() {
    let mut plan = success("超时前半句");
    plan.body = sse("超时前半句", false);
    plan.stall = true;
    let (endpoint, _, task) = server(vec![plan]).await;
    let result = DeepSeekClient::fixture(endpoint, Duration::from_millis(80))
        .stream(
            &secret(),
            &ChatSettings::default(),
            &turns(),
            &CancellationToken::new(),
            |_| true,
        )
        .await;
    assert_eq!(result.error.unwrap().code, "TIMEOUT");
    assert_eq!(result.content, "超时前半句");
    task.abort();
    let (endpoint, _, task) = server(vec![Plan {
        status: 200,
        extra: "Content-Type: text/event-stream\r\n".into(),
        body: sse("不完整", false),
        stall: false,
    }])
    .await;
    let result = DeepSeekClient::fixture(endpoint, Duration::from_secs(1))
        .stream(
            &secret(),
            &ChatSettings::default(),
            &turns(),
            &CancellationToken::new(),
            |_| true,
        )
        .await;
    assert_eq!(result.error.unwrap().code, "STREAM_INCOMPLETE");
    task.await.unwrap();
}
#[tokio::test]
async fn redirects_are_rejected_without_forwarding_credentials() {
    let (endpoint, requests, task) = server(vec![Plan {
        status: 302,
        extra: "Location: http://127.0.0.1:1/steal\r\n".into(),
        body: Vec::new(),
        stall: false,
    }])
    .await;
    let result = DeepSeekClient::fixture(endpoint, Duration::from_secs(1))
        .stream(
            &secret(),
            &ChatSettings::default(),
            &turns(),
            &CancellationToken::new(),
            |_| true,
        )
        .await;
    assert_eq!(result.error.unwrap().code, "STREAM_INVALID");
    task.await.unwrap();
    assert_eq!(requests.lock().unwrap().len(), 1);
}

struct MockVault(Mutex<Option<String>>);
impl SecretStore for MockVault {
    fn backend_name(&self) -> &'static str {
        "explicit mock vault"
    }
    fn get(&self) -> Result<Secret, VaultError> {
        Secret::new(self.0.lock().unwrap().clone().ok_or(VaultError::Missing)?)
    }
    fn set(&self, key: &Secret) -> Result<(), VaultError> {
        *self.0.lock().unwrap() = Some(key.expose().into());
        Ok(())
    }
    fn delete(&self) -> Result<(), VaultError> {
        *self.0.lock().unwrap() = None;
        Ok(())
    }
}
fn input(conversation: &str, text: &str) -> StartChat {
    StartChat {
        request_id: Uuid::new_v4().to_string(),
        conversation_id: conversation.into(),
        text: Some(text.into()),
        regenerate_user_id: None,
    }
}
fn service(endpoint: String) -> (Arc<ChatService>, String) {
    let mut store = Store::open(":memory:").unwrap();
    let conversation = store.create_conversation("服务测试").unwrap().id;
    (
        Arc::new(ChatService::new(
            Arc::new(Mutex::new(store)),
            Arc::new(MockVault(Mutex::new(Some(FIXTURE_KEY.into())))),
            DeepSeekClient::fixture(endpoint, Duration::from_secs(2)),
        )),
        conversation,
    )
}
fn observer() -> (Observer, mpsc::UnboundedReceiver<ChatEvent>) {
    let (tx, rx) = mpsc::unbounded_channel();
    (Arc::new(move |event| tx.send(event).is_ok()), rx)
}
async fn final_event(rx: &mut mpsc::UnboundedReceiver<ChatEvent>) -> ChatMessage {
    tokio::time::timeout(Duration::from_secs(3), async {
        while let Some(event) = rx.recv().await {
            match event {
                ChatEvent::Finished { message, .. } => return *message,
                ChatEvent::Failed { error, .. } => {
                    panic!("unexpected fixture persistence failure: {error}")
                }
                _ => {}
            }
        }
        panic!("fixture channel closed")
    })
    .await
    .unwrap()
}
async fn idle(service: &ChatService) {
    for _ in 0..100 {
        if service.active_request().is_none() {
            return;
        }
        tokio::task::yield_now().await;
    }
    panic!("service did not clear active request")
}
#[tokio::test]
async fn service_persists_stream_and_reuses_user_on_regenerate_with_clean_context() {
    let (endpoint, requests, task) = server(vec![
        success("旧版本回复"),
        success("新版本回复"),
        success("第二轮回答"),
    ])
    .await;
    let (service, c) = service(endpoint);
    let (observe, mut rx) = observer();
    let first = service.start(input(&c, "第一轮"), observe.clone()).unwrap();
    assert_eq!(final_event(&mut rx).await.state, "complete");
    idle(&service).await;
    let second = service
        .start(
            StartChat {
                request_id: Uuid::new_v4().to_string(),
                conversation_id: c.clone(),
                text: None,
                regenerate_user_id: Some(first.user_message_id.clone()),
            },
            observe.clone(),
        )
        .unwrap();
    final_event(&mut rx).await;
    idle(&service).await;
    service.start(input(&c, "继续聊"), observe).unwrap();
    final_event(&mut rx).await;
    idle(&service).await;
    {
        let store = service.store.lock().unwrap();
        let rows = store.chat_messages(&c).unwrap();
        assert_eq!(rows.iter().filter(|m| m.role == "user").count(), 2);
        assert_ne!(first.assistant_id, second.assistant_id);
        assert_eq!(store.usage_summary().unwrap().measured_requests, 3);
    }
    task.await.unwrap();
    let captured = requests.lock().unwrap();
    let context = captured[2].body["messages"].to_string();
    assert!(context.contains("新版本回复"));
    assert!(!context.contains("旧版本回复"));
    assert!(!context.contains(FIXTURE_KEY));
}
#[tokio::test]
async fn service_stop_is_durable_and_cannot_duplicate_user_message() {
    let mut plan = success("等待中");
    plan.body = sse("等待中", false);
    plan.stall = true;
    let (endpoint, _, task) = server(vec![plan]).await;
    let (service, c) = service(endpoint);
    let (observe, mut rx) = observer();
    let run = service
        .start(input(&c, "停止测试"), observe.clone())
        .unwrap();
    assert_eq!(
        service
            .start(input(&c, "重复发送"), observe)
            .unwrap_err()
            .code,
        "BUSY"
    );
    while let Some(event) = rx.recv().await {
        if matches!(event, ChatEvent::Delta { .. }) {
            break;
        }
    }
    assert_eq!(
        service.active_generation(),
        Some((run.request_id.clone(), c.clone()))
    );
    assert!(service.stop_and_wait(&run.request_id).await.unwrap());
    assert!(service.active_generation().is_none());
    assert!(!service.stop_and_wait(&run.request_id).await.unwrap());
    let final_message = final_event(&mut rx).await;
    assert_eq!(final_message.state, "interrupted");
    assert_eq!(final_message.content, "等待中");
    idle(&service).await;
    assert_eq!(
        service
            .store
            .lock()
            .unwrap()
            .chat_messages(&c)
            .unwrap()
            .iter()
            .filter(|m| m.role == "user")
            .count(),
        1
    );
    task.abort();
}
#[tokio::test]
async fn credential_delete_cancels_active_generation_and_removes_mock_key() {
    let mut plan = success("进行中");
    plan.body = sse("进行中", false);
    plan.stall = true;
    let (endpoint, _, task) = server(vec![plan]).await;
    let (service, c) = service(endpoint);
    let (observe, mut rx) = observer();
    service.start(input(&c, "删密钥测试"), observe).unwrap();
    while let Some(event) = rx.recv().await {
        if matches!(event, ChatEvent::Delta { .. }) {
            break;
        }
    }
    service.replace_key(None).await.unwrap();
    assert!(!service.vault.has().unwrap());
    assert_eq!(final_event(&mut rx).await.state, "interrupted");
    task.abort();
}
#[tokio::test]
async fn missing_key_has_explicit_failure_and_still_keeps_sent_user_text() {
    let (service, c) = service("http://127.0.0.1:1/chat/completions".into());
    service.replace_key(None).await.unwrap();
    let (observe, mut rx) = observer();
    service.start(input(&c, "保留用户消息"), observe).unwrap();
    let response = final_event(&mut rx).await;
    assert_eq!(response.error_code.as_deref(), Some("KEY_NOT_CONFIGURED"));
    assert_eq!(response.state, "failed");
    assert!(
        service
            .store
            .lock()
            .unwrap()
            .message_contents()
            .unwrap()
            .contains(&"保留用户消息".into())
    );
}

#[tokio::test]
async fn companion_context_reaches_the_actual_request_without_extra_analysis_calls() {
    let (endpoint, requests, task) = server(vec![success("只有这一条聊天模型请求")]).await;
    let (service, c) = service(endpoint);
    let persona = service.store.lock().unwrap().profile_id.clone();
    service
        .store
        .lock()
        .unwrap()
        .edit_companion_memory(
            &persona,
            &companion_core::companion::memory::MemoryEdit {
                id: None,
                expected_version: None,
                expected_revision: None,
                text: "我喜欢去海边看星星".into(),
                kind: "semantic".into(),
                importance_milli: 900,
                pinned: true,
                api_allowed: true,
                context: None,
            },
        )
        .unwrap();
    let (observe, mut events) = observer();
    service
        .start(input(&c, "星星适合什么时候看？谢谢你一直陪着我"), observe)
        .unwrap();
    assert_eq!(final_event(&mut events).await.state, "complete");
    idle(&service).await;
    task.await.unwrap();
    let captured = requests.lock().unwrap();
    assert_eq!(captured.len(), 1);
    let system = captured[0].body["messages"][0]["content"].as_str().unwrap();
    assert!(system.contains("初次相识"));
    assert!(system.contains("我喜欢去海边看星星"));
    assert!(system.contains("仅虚拟安排"));
    assert!(!system.contains(FIXTURE_KEY));
    let store = service.store.lock().unwrap();
    assert_eq!(store.bond_snapshot(&persona).unwrap().applied_events, 1);
    assert_eq!(store.usage_summary().unwrap().measured_requests, 1);
}

#[tokio::test]
async fn natural_questions_in_the_permanent_thread_enable_only_authorized_memory_tools() {
    let (endpoint, requests, task) = server(vec![success("回应追问"), success("普通回复")]).await;
    let (service, _) = service(endpoint);
    let persona = service.store.lock().unwrap().personas().unwrap().remove(0);
    let thread = &persona.main_conversation_id;

    let (observe, mut events) = observer();
    service
        .start(input(thread, "接下来会怎样？"), observe)
        .unwrap();
    assert_eq!(final_event(&mut events).await.state, "complete");
    idle(&service).await;

    {
        let mut store = service.store.lock().unwrap();
        let mut preferences = store.companion_preferences(&persona.id).unwrap();
        preferences.memory_tools = false;
        store
            .save_companion_preferences(&persona.id, &preferences)
            .unwrap();
    }
    let (observe, mut events) = observer();
    service
        .start(input(thread, "现在说哪一个？"), observe)
        .unwrap();
    assert_eq!(final_event(&mut events).await.state, "complete");
    task.await.unwrap();

    let captured = requests.lock().unwrap();
    assert_eq!(captured.len(), 2);
    assert_eq!(
        captured[0].body["tools"][0]["function"]["name"],
        "lookup_memory"
    );
    assert!(captured[1].body.get("tools").is_none());
}

#[tokio::test]
async fn context_budget_rejection_keeps_input_and_closes_the_generation_without_network() {
    let (endpoint, requests, task) = server(vec![]).await;
    let (service, c) = service(endpoint);
    let persona = service.store.lock().unwrap().profile_id.clone();
    let settings = ChatSettings {
        personality: "甲".repeat(3000),
        ..Default::default()
    };
    service
        .store
        .lock()
        .unwrap()
        .save_persona_settings(&persona, &settings)
        .unwrap();
    let prefs = companion_core::companion::CompanionPreferences {
        context_budget_bytes: 8000,
        ..Default::default()
    };
    service
        .store
        .lock()
        .unwrap()
        .save_companion_preferences(&persona, &prefs)
        .unwrap();
    let (observe, _) = observer();
    let error = service
        .start(input(&c, "本次输入必须保留"), observe)
        .unwrap_err();
    assert_eq!(error.code, "CONTEXT_BUDGET_EXCEEDED");
    assert!(service.active_request().is_none());
    task.await.unwrap();
    assert!(requests.lock().unwrap().is_empty());
    assert!(
        service
            .store
            .lock()
            .unwrap()
            .chat_messages(&c)
            .unwrap()
            .iter()
            .any(|m| m.role == "user" && m.content == "本次输入必须保留")
    );
}

fn seed_life(service: &ChatService) -> String {
    use companion_core::companion::{CompanionPreferences, living::LifePlanInput};
    let mut s = service.store.lock().unwrap();
    s.set_device_platform("windows").unwrap();
    let p = s.active_persona_id().unwrap();
    s.save_companion_preferences(
        &p,
        &CompanionPreferences {
            proactive_enabled: true,
            proactive_model_enabled: true,
            proactive_token_budget: 20000,
            quiet_start_minute: 0,
            quiet_end_minute: 0,
            ..Default::default()
        },
    )
    .unwrap();
    s.create_life_plan(
        &p,
        &LifePlanInput {
            name: "有来源的虚拟计划".into(),
            kind: "create".into(),
            steps: 1,
            duration_ms: 30000,
        },
        1000000,
    )
    .unwrap();
    for n in 0..3 {
        s.advance_life_at(1000000 + n * 30000, 1000000 + n * 30000, true)
            .unwrap();
    }
    p
}
#[tokio::test]
async fn proactive_model_uses_real_loopback_http_and_records_measured_life_tokens_once() {
    let (endpoint, requests, task) = server(vec![success("合成分享：虚拟创作安排结束了。")]).await;
    let (service, _) = service(endpoint);
    let p = seed_life(&service);
    assert_eq!(service.life_tick(1090000, 1090000, true).await.unwrap(), 1);
    assert_eq!(service.life_tick(1120000, 1120000, true).await.unwrap(), 0);
    let request = requests.lock().unwrap();
    assert_eq!(request.len(), 1);
    assert_eq!(request[0].body["max_tokens"], 256);
    assert!(request[0].body.to_string().contains("virtual"));
    assert!(!request[0].body.to_string().contains(FIXTURE_KEY));
    drop(request);
    assert_eq!(
        service
            .store
            .lock()
            .unwrap()
            .life_usage_window(&p, 0, 2000000)
            .unwrap()["by_activity"][0]["prompt_tokens"],
        9
    );
    task.abort();
}
#[tokio::test]
async fn absent_key_and_disabled_proactive_never_open_provider_connection() {
    let (endpoint, requests, task) = server(vec![]).await;
    let (service, _) = service(endpoint);
    let p = seed_life(&service);
    service.vault.delete().unwrap();
    assert_eq!(service.life_tick(1090000, 1090000, true).await.unwrap(), 0);
    assert!(requests.lock().unwrap().is_empty());
    service.vault.set(&secret()).unwrap();
    {
        let mut s = service.store.lock().unwrap();
        let mut prefs = s.companion_preferences(&p).unwrap();
        prefs.proactive_enabled = false;
        s.save_companion_preferences(&p, &prefs).unwrap();
    }
    assert_eq!(service.life_tick(1120000, 1120000, true).await.unwrap(), 0);
    assert!(requests.lock().unwrap().is_empty());
    task.abort();
}

#[tokio::test]
async fn pet_chat_rejects_a_stale_persona_and_writes_to_the_shared_permanent_thread() {
    let (endpoint, requests, server_task) = server(vec![success("桌宠的实际测试回复")]).await;
    let (service, _) = service(endpoint);
    let (first, second) = {
        let mut store = service.store.lock().unwrap();
        let first = store.personas().unwrap().remove(0);
        let second = store.create_persona("另一位", "保持平静").unwrap();
        store.select_persona(&second.id).unwrap();
        (first, second)
    };
    let (observe, mut events) = observer();
    let stale = service
        .start_for_active_persona(
            input(&first.main_conversation_id, "这条草稿不应被误送"),
            &first.id,
            observe.clone(),
        )
        .unwrap_err();
    assert_eq!(stale.code, "PET_PERSONA_CHANGED");
    assert!(requests.lock().unwrap().is_empty());
    let prepared = service
        .start_for_active_persona(
            input(&second.main_conversation_id, "桌宠快聊实验"),
            &second.id,
            observe,
        )
        .unwrap();
    let finished = final_event(&mut events).await;
    assert_eq!(finished.id, prepared.assistant_id);
    server_task.await.unwrap();
    let store = service.store.lock().unwrap();
    assert!(
        store
            .chat_messages(&first.main_conversation_id)
            .unwrap()
            .is_empty()
    );
    let shared = store.chat_messages(&second.main_conversation_id).unwrap();
    assert_eq!(shared.iter().filter(|m| m.role == "user").count(), 1);
    assert!(
        shared
            .iter()
            .any(|m| m.id == finished.id && m.state == "complete")
    );
}

#[tokio::test]
async fn cancelling_the_pending_share_does_not_make_a_provider_request() {
    let (endpoint, requests, task) = server(vec![success("不能在取消后发送")]).await;
    let (service, _) = service(endpoint);
    seed_life(&service);
    let worker = service.clone();
    let delayed =
        tokio::spawn(async move { worker.life_tick_delayed(1090000, 1090000, true).await });
    tokio::time::timeout(std::time::Duration::from_secs(2), async {
        while !service.share_is_pending() {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    service.cancel_life_generation();
    assert_eq!(delayed.await.unwrap().unwrap(), 0);
    assert!(requests.lock().unwrap().is_empty());
    task.abort();
}

fn lookup_plan(id: &str, args: &str) -> Plan {
    let data = [
        json!({"choices":[{"index":0,"delta":{"reasoning_content":"fixture opaque reasoning","tool_calls":[{
            "index":0,"id":id,"type":"function","function":{"name":"lookup_memory","arguments":""}}]},"finish_reason":null}]}),
        json!({"choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"function":{"arguments":args}}]},"finish_reason":null}]}),
        json!({"choices":[{"index":0,"delta":{},"finish_reason":"tool_calls"}],
            "usage":{"prompt_tokens":12,"completion_tokens":6,"total_tokens":18,"prompt_cache_hit_tokens":5,
                "prompt_cache_miss_tokens":7,"completion_tokens_details":{"reasoning_tokens":3}}}),
    ];
    let mut plan = success("");
    plan.body = (data
        .into_iter()
        .map(|object| format!("data: {object}\n\n"))
        .collect::<String>()
        + "data: [DONE]\n\n")
        .into_bytes();
    plan
}

#[tokio::test]
async fn diary_is_composed_by_the_provider_then_recalled_by_the_actual_chat_tool() {
    use companion_core::companion::{agent::EvidenceQuery, diary::DiaryChange};
    let (endpoint, calls, server_task) = server(vec![
        success(r#"{"write":true,"title":"海岸电台","body":"我记下那段海岸电台的谈话。海边的声音让我想起了鲸鱼。","virtual_interest":"海洋广播"}"#),
        lookup_plan("week_1",r#"{"query":"海岸电台","source":"diary"}"#),
        lookup_plan("week_2",r#"{"source":"diary","query":"海岸电台"}"#),
        success("海岸电台的对话在我的日记里留了一笔。"),
    ]).await;
    let (service, _) = service(endpoint);
    let now = companion_core::chat::now_ms();
    let (persona, thread) = {
        let mut store = service.store.lock().unwrap();
        store.set_device_platform("windows").unwrap();
        let persona = store.personas().unwrap().remove(0);
        let thread = persona.main_conversation_id.clone();
        let mut preferences = store.companion_preferences(&persona.id).unwrap();
        preferences.diary_enabled = true;
        preferences.life_enabled = false;
        preferences.automatic_memory = false;
        preferences.proactive_token_budget = 12000;
        store
            .save_companion_preferences(&persona.id, &preferences)
            .unwrap();
        let turn = input(&thread, "周末我和你聊起了海岸电台的录音，潮声真的很清楚。");
        store.begin_chat(&turn, &ChatSettings::default()).unwrap();
        store
            .finish_chat(
                &turn.request_id,
                "潮声这么清楚，很值得听。",
                "complete",
                None,
                None,
                None,
            )
            .unwrap();
        (persona, thread)
    };
    let tick_time = now + 1000;
    service
        .life_tick_delayed(tick_time, 1000, true)
        .await
        .unwrap();
    let diary = {
        let mut store = service.store.lock().unwrap();
        let entry = store
            .list_diary(&persona.id, &EvidenceQuery::default())
            .unwrap()
            .remove(0);
        assert_eq!(entry.source_kind, "chat");
        assert_eq!(entry.title, "海岸电台");
        assert!(!entry.allow_chat && !entry.allow_proactive && !entry.sync_allowed);
        let other = store.create_persona("另一位", "简洁").unwrap();
        assert!(
            store
                .list_diary(&other.id, &EvidenceQuery::default())
                .unwrap()
                .is_empty()
        );
        assert!(
            store
                .change_diary(
                    &other.id,
                    &entry.id,
                    &DiaryChange {
                        delete: true,
                        ..Default::default()
                    },
                    tick_time
                )
                .is_err()
        );
        store
            .change_diary(
                &persona.id,
                &entry.id,
                &DiaryChange {
                    allow_chat: Some(true),
                    ..Default::default()
                },
                tick_time,
            )
            .unwrap();
        entry
    };
    let (observe, mut events) = observer();
    service
        .start(input(&thread, "海岸电台那段，然后呢？"), observe)
        .unwrap();
    let response = final_event(&mut events).await;
    assert_eq!(response.content, "海岸电台的对话在我的日记里留了一笔。");
    server_task.await.unwrap();
    {
        let calls = calls.lock().unwrap();
        assert_eq!(calls.len(), 4);
        assert_eq!(calls[0].body["response_format"]["type"], "json_object");
        assert!(calls[0].body.to_string().contains("潮声真的很清楚"));
        assert_eq!(
            calls[1].body["tools"][0]["function"]["name"],
            "lookup_memory"
        );
        assert!(
            calls[2]
                .body
                .to_string()
                .contains("persona_diary_reflection")
        );
        assert!(
            calls[2]
                .body
                .to_string()
                .contains("海边的声音让我想起了鲸鱼")
        );
        assert!(calls[3].body.to_string().contains("query_already_used"));
        assert_eq!(calls[3].body["tool_choice"], "none");
        assert!(!response.content.contains("opaque"));
    }
    let mut store = service.store.lock().unwrap();
    let snapshot = store
        .companion_snapshot(&persona.id, companion_core::chat::now_ms() + 2000)
        .unwrap();
    let rows = snapshot["meter"]["rows"].as_array().unwrap();
    let measured = rows
        .iter()
        .find(|row| row["purpose"] == "memory_tool")
        .unwrap();
    assert_eq!(measured["requests"], 3);
    assert_eq!(measured["input"], 33);
    let journal = rows.iter().find(|row| row["purpose"] == "diary").unwrap();
    assert_eq!(journal["requests"], 1);
    assert_eq!(journal["output"], 3);
    assert!(journal["estimated_micros"].is_null());
    store
        .change_diary(
            &persona.id,
            &diary.id,
            &DiaryChange {
                delete: true,
                ..Default::default()
            },
            tick_time + 1000,
        )
        .unwrap();
    let evidence = store
        .lookup_agent_evidence(
            &persona.id,
            &EvidenceQuery {
                query: "海岸电台".into(),
                source: companion_core::companion::agent::EvidenceSource::Diary,
                ..Default::default()
            },
            true,
            None,
            6000,
        )
        .unwrap();
    assert_eq!(evidence["items"], json!([]));
}

#[tokio::test]
async fn a_standalone_android_diary_uses_its_foreground_signal() {
    use companion_core::companion::agent::EvidenceQuery;
    let (endpoint, calls, task) = server(vec![success(
        r#"{"write":true,"title":"夏天的雨声","body":"我听她聊起了窗边的夏雨。"}"#,
    )])
    .await;
    let (service, _) = service(endpoint);
    let now = companion_core::chat::now_ms() + 2000;
    let persona = {
        let mut store = service.store.lock().unwrap();
        store.set_device_platform("android").unwrap();
        let persona = store.personas().unwrap().remove(0);
        let turn = input(
            &persona.main_conversation_id,
            "我上午还特地录了从窗边传来的夏天雨声。",
        );
        store.begin_chat(&turn, &ChatSettings::default()).unwrap();
        store
            .finish_chat(
                &turn.request_id,
                "那段雨声留得很清楚。",
                "complete",
                None,
                None,
                None,
            )
            .unwrap();
        store.request_diary(&persona.id, now).unwrap();
        store.record_life_presence(now, false).unwrap();
        persona
    };
    service.diary_tick_if_focused(now).await.unwrap();
    assert!(calls.lock().unwrap().is_empty());
    service
        .store
        .lock()
        .unwrap()
        .record_life_presence(now, true)
        .unwrap();
    service.diary_tick_if_focused(now + 46_000).await.unwrap();
    assert!(calls.lock().unwrap().is_empty());
    service
        .store
        .lock()
        .unwrap()
        .record_life_presence(now + 60_000, true)
        .unwrap();
    service.diary_tick_if_focused(now + 60_000).await.unwrap();
    task.await.unwrap();
    assert_eq!(
        service
            .store
            .lock()
            .unwrap()
            .list_diary(&persona.id, &EvidenceQuery::default())
            .unwrap()[0]
            .title,
        "夏天的雨声"
    );
}

#[tokio::test]
async fn standalone_phone_dispatches_one_metered_life_decision_and_persists_its_virtual_activity() {
    use companion_core::companion::CompanionPreferences;

    let plan = success(
        r#"{"action":"activity","kind":"create","title":"为虚拟书房画鲸鱼书签","minutes":25}"#,
    );
    let (endpoint, requests, server) = server(vec![plan]).await;
    let (service, _) = service(endpoint);
    let now = companion_core::chat::now_ms();
    let persona = {
        let mut store = service.store.lock().unwrap();
        store.set_device_platform("android").unwrap();
        let persona = store.active_persona_id().unwrap();
        store
            .save_companion_preferences(
                &persona,
                &CompanionPreferences {
                    life_model_enabled: true,
                    proactive_token_budget: 16000,
                    ..Default::default()
                },
            )
            .unwrap();
        persona
    };
    service.life_tick_delayed(now, 10_000, true).await.unwrap();
    for tick in 1..=3 {
        service
            .life_tick_delayed(now + 30_000 * tick, 10_000 + 30_000 * tick, true)
            .await
            .unwrap();
    }
    tokio::time::timeout(Duration::from_secs(4), server)
        .await
        .expect("Expected one provider request")
        .unwrap();
    let requests = requests.lock().unwrap();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].body["response_format"]["type"], "json_object");
    let store = service.store.lock().unwrap();
    let snapshot = store.life_snapshot(&persona, now + 90_000).unwrap();
    assert!(
        snapshot["current"]["label"]
            .as_str()
            .unwrap()
            .contains("鲸鱼书签")
    );
    assert_eq!(snapshot["current"]["execution_kind"], "virtual");
    assert_eq!(
        snapshot["daily_cost"]["by_activity"][0]["activity"],
        "life_decision"
    );
    assert_eq!(snapshot["daily_cost"]["by_activity"][0]["requests"], 1);
    assert_eq!(snapshot["daily_cost"]["by_activity"][0]["prompt_tokens"], 9);
}
