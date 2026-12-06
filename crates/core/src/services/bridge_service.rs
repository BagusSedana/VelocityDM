use crate::engine::Engine;
use crate::error::CoreError;
use crate::events::EngineEvent;
use crate::models::AddTaskOptions;
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;
use tokio_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};
use tokio_tungstenite::tungstenite::http::StatusCode;
use tokio_tungstenite::tungstenite::Message;

pub const CANDIDATE_BRIDGE_PORTS: &[u16] = &[17320, 17321, 17322, 17323, 17324];

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
enum ClientMsg {
    #[serde(rename_all = "camelCase")]
    Hello {
        #[allow(dead_code)]
        protocol_version: u32,
        #[allow(dead_code)]
        extension_version: String,
        token: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    PairRequest { code: String },
    #[serde(rename_all = "camelCase")]
    CreateTask {
        url: String,
        filename: Option<String>,
        referer_url: Option<String>,
        #[serde(default)]
        headers: BTreeMap<String, String>,
        #[allow(dead_code)]
        file_size: Option<u64>,
        #[allow(dead_code)]
        source: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    RelinkCapture {
        task_id: Option<String>,
        url: String,
        #[allow(dead_code)]
        referer_url: Option<String>,
        #[serde(default)]
        headers: BTreeMap<String, String>,
    },
    #[serde(rename_all = "camelCase")]
    TaskAction { task_id: String, action: String },
    SubscribeTasks,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct TaskSummary {
    id: String,
    filename: String,
    status: String,
    total_size: Option<u64>,
    downloaded_bytes: u64,
    speed_bps: u64,
}

#[derive(Debug, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
enum ServerMsg {
    #[serde(rename_all = "camelCase")]
    HelloAck {
        protocol_version: u32,
        app_version: String,
        authenticated: bool,
        relink_task_id: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    PairResult {
        ok: bool,
        token: Option<String>,
        error: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    CreateTaskResult {
        ok: bool,
        task_id: Option<String>,
        error: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    TaskSnapshot { tasks: Vec<TaskSummary> },
    #[serde(rename_all = "camelCase")]
    Error { code: String, message: String },
}

pub struct BrowserBridgeService {
    port: u16,
    connected_clients: Arc<AtomicUsize>,
    relink_task_id: Arc<Mutex<Option<String>>>,
    stop_tx: watch::Sender<bool>,
}

impl BrowserBridgeService {
    pub async fn start(engine: Arc<Engine>, ports: &[u16]) -> Result<Arc<Self>, CoreError> {
        let mut bound_listener: Option<TcpListener> = None;
        for &p in ports {
            if let Ok(l) = TcpListener::bind(("127.0.0.1", p)).await {
                bound_listener = Some(l);
                break;
            }
        }
        let listener = bound_listener.ok_or_else(|| {
            CoreError::Other("Unable to bind local BrowserBridge WebSocket port".to_string())
        })?;
        let actual_port = listener.local_addr()?.port();

        let (stop_tx, mut stop_rx) = watch::channel(false);
        let connected_clients = Arc::new(AtomicUsize::new(0));
        let relink_task_id: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));

        let svc = Arc::new(Self {
            port: actual_port,
            connected_clients: Arc::clone(&connected_clients),
            relink_task_id: Arc::clone(&relink_task_id),
            stop_tx,
        });

        engine.emit_bridge_status(Some(actual_port), 0);

        let eng_accept = Arc::clone(&engine);
        let clients_accept = Arc::clone(&connected_clients);
        let relink_accept = Arc::clone(&relink_task_id);

        tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = stop_rx.changed() => {
                        if *stop_rx.borrow() {
                            break;
                        }
                    }
                    accepted = listener.accept() => {
                        let Ok((stream, _peer)) = accepted else { continue };
                        let eng = Arc::clone(&eng_accept);
                        let clients = Arc::clone(&clients_accept);
                        let relink = Arc::clone(&relink_accept);
                        let crx = stop_rx.clone();
                        tokio::spawn(async move {
                            handle_connection(stream, eng, actual_port, clients, relink, crx).await;
                        });
                    }
                }
            }
            eng_accept.emit_bridge_status(None, 0);
        });

        Ok(svc)
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn connected_clients(&self) -> usize {
        self.connected_clients.load(Ordering::Relaxed)
    }

    pub fn set_relink_task(&self, task_id: Option<String>) {
        let mut g = self.relink_task_id.lock().expect("relink lock poisoned");
        *g = task_id;
    }

    pub fn stop(&self) {
        let _ = self.stop_tx.send(true);
    }
}

fn is_allowed_origin(origin: Option<&str>) -> bool {
    match origin {
        None => true, // Native / local CLI client without browser Origin header
        Some(o) => {
            let lower = o.to_ascii_lowercase();
            lower.starts_with("chrome-extension://")
                || lower.starts_with("moz-extension://")
                || lower.starts_with("extension://")
        }
    }
}

async fn handle_connection(
    stream: TcpStream,
    engine: Arc<Engine>,
    port: u16,
    clients: Arc<AtomicUsize>,
    relink_task_id: Arc<Mutex<Option<String>>>,
    mut stop_rx: watch::Receiver<bool>,
) {
    let ws_res = tokio_tungstenite::accept_hdr_async(
        stream,
        |req: &Request, resp: Response| -> Result<Response, ErrorResponse> {
            let origin = req.headers().get("origin").and_then(|v| v.to_str().ok());
            if !is_allowed_origin(origin) {
                let mut err = ErrorResponse::new(Some("Forbidden origin".to_string()));
                *err.status_mut() = StatusCode::FORBIDDEN;
                return Err(err);
            }
            Ok(resp)
        },
    )
    .await;

    let Ok(mut ws) = ws_res else {
        return;
    };

    let count = clients.fetch_add(1, Ordering::SeqCst) + 1;
    engine.emit_bridge_status(Some(port), count);

    let mut is_authenticated = false;
    let mut subscribed = false;
    let mut event_rx = engine.subscribe();

    loop {
        tokio::select! {
            _ = stop_rx.changed() => {
                if *stop_rx.borrow() {
                    break;
                }
            }
            ev = event_rx.recv(), if subscribed && is_authenticated => {
                match ev {
                    Ok(EngineEvent::TaskAdded { .. })
                    | Ok(EngineEvent::TaskUpdated { .. })
                    | Ok(EngineEvent::TaskCompleted { .. })
                    | Ok(EngineEvent::TaskFailed { .. })
                    | Ok(EngineEvent::TaskRemoved { .. })
                    | Ok(EngineEvent::TaskProgress { .. }) => {
                        let _ = send_snapshot(&mut ws, &engine).await;
                    }
                    _ => {}
                }
            }
            incoming = ws.next() => {
                let Some(Ok(msg)) = incoming else { break };
                let text = match msg {
                    Message::Text(t) => t,
                    Message::Close(_) => break,
                    Message::Ping(p) => {
                        let _ = ws.send(Message::Pong(p)).await;
                        continue;
                    }
                    _ => continue,
                };

                let parsed: ClientMsg = match serde_json::from_str(&text) {
                    Ok(m) => m,
                    Err(e) => {
                        let _ = send_json(&mut ws, &ServerMsg::Error {
                            code: "badRequest".to_string(),
                            message: e.to_string(),
                        }).await;
                        continue;
                    }
                };

                match parsed {
                    ClientMsg::Hello { token, .. } => {
                        let settings = engine.get_settings().unwrap_or_default();
                        if let Some(tok) = token {
                            if !tok.is_empty() && tok == settings.bridge_token {
                                is_authenticated = true;
                            }
                        }
                        let active_relink = relink_task_id.lock().expect("relink lock").clone();
                        let _ = send_json(&mut ws, &ServerMsg::HelloAck {
                            protocol_version: 1,
                            app_version: crate::version().to_string(),
                            authenticated: is_authenticated,
                            relink_task_id: active_relink,
                        }).await;
                    }
                    ClientMsg::PairRequest { code } => {
                        let settings = engine.get_settings().unwrap_or_default();
                        if code.trim().eq_ignore_ascii_case(settings.pairing_code.trim()) {
                            is_authenticated = true;
                            let _ = send_json(&mut ws, &ServerMsg::PairResult {
                                ok: true,
                                token: Some(settings.bridge_token),
                                error: None,
                            }).await;
                        } else {
                            let _ = send_json(&mut ws, &ServerMsg::PairResult {
                                ok: false,
                                token: None,
                                error: Some("Invalid pairing code".to_string()),
                            }).await;
                        }
                    }
                    ClientMsg::SubscribeTasks => {
                        if !is_authenticated {
                            let _ = send_unauth(&mut ws).await;
                            continue;
                        }
                        subscribed = true;
                        let _ = send_snapshot(&mut ws, &engine).await;
                    }
                    ClientMsg::CreateTask { url, filename, referer_url, headers, .. } => {
                        if !is_authenticated {
                            let _ = send_unauth(&mut ws).await;
                            continue;
                        }
                        let res = engine.add_task(AddTaskOptions {
                            url,
                            referer_url,
                            filename,
                            output_folder: None,
                            category_id: None,
                            queue_id: None,
                            connections: None,
                            speed_limit_bps: None,
                            headers,
                            description: "Captured from browser".to_string(),
                            conflict_policy: None,
                            start_immediately: true,
                            probed: None,
                        }).await;
                        let reply = match res {
                            Ok(t) => ServerMsg::CreateTaskResult { ok: true, task_id: Some(t.id), error: None },
                            Err(e) => ServerMsg::CreateTaskResult { ok: false, task_id: None, error: Some(e.to_string()) },
                        };
                        let _ = send_json(&mut ws, &reply).await;
                    }
                    ClientMsg::RelinkCapture { task_id, url, headers, .. } => {
                        if !is_authenticated {
                            let _ = send_unauth(&mut ws).await;
                            continue;
                        }
                        let tid = task_id.or_else(|| relink_task_id.lock().expect("relink lock").take());
                        if let Some(id) = tid {
                            match engine.relink_task(&id, &url, headers).await {
                                Ok(t) => {
                                    let _ = engine.start_task(&t.id).await;
                                    let _ = send_json(&mut ws, &ServerMsg::CreateTaskResult {
                                        ok: true,
                                        task_id: Some(t.id),
                                        error: None,
                                    }).await;
                                }
                                Err(e) => {
                                    let _ = send_json(&mut ws, &ServerMsg::CreateTaskResult {
                                        ok: false,
                                        task_id: None,
                                        error: Some(e.to_string()),
                                    }).await;
                                }
                            }
                        }
                    }
                    ClientMsg::TaskAction { task_id, action } => {
                        if !is_authenticated {
                            let _ = send_unauth(&mut ws).await;
                            continue;
                        }
                        match action.as_str() {
                            "pause" => { let _ = engine.pause_task(&task_id).await; }
                            "resume" => { let _ = engine.start_task(&task_id).await; }
                            "remove" => { let _ = engine.remove_task(&task_id, false).await; }
                            _ => {}
                        }
                        let _ = send_snapshot(&mut ws, &engine).await;
                    }
                }
            }
        }
    }

    let remaining = clients.fetch_sub(1, Ordering::SeqCst).saturating_sub(1);
    engine.emit_bridge_status(Some(port), remaining);
}

async fn send_json(
    ws: &mut tokio_tungstenite::WebSocketStream<TcpStream>,
    msg: &ServerMsg,
) -> Result<(), tokio_tungstenite::tungstenite::Error> {
    let text = serde_json::to_string(msg).unwrap_or_default();
    ws.send(Message::Text(text.into())).await
}

async fn send_unauth(
    ws: &mut tokio_tungstenite::WebSocketStream<TcpStream>,
) -> Result<(), tokio_tungstenite::tungstenite::Error> {
    send_json(
        ws,
        &ServerMsg::Error {
            code: "unauthorized".to_string(),
            message: "Extension must pair with VelocityDM before issuing commands".to_string(),
        },
    )
    .await
}

async fn send_snapshot(
    ws: &mut tokio_tungstenite::WebSocketStream<TcpStream>,
    engine: &Engine,
) -> Result<(), tokio_tungstenite::tungstenite::Error> {
    let tasks = engine
        .list_tasks()
        .unwrap_or_default()
        .into_iter()
        .take(20)
        .map(|t| TaskSummary {
            id: t.id,
            filename: t.filename,
            status: t.status.as_str().to_string(),
            total_size: t.total_size,
            downloaded_bytes: t.downloaded_bytes,
            speed_bps: t.speed_bps,
        })
        .collect();
    send_json(ws, &ServerMsg::TaskSnapshot { tasks }).await
}
