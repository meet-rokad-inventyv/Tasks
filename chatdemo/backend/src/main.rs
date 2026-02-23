use std::sync::Arc;
use tokio::net::TcpListener;
use tokio_tungstenite::accept_async;
use tokio_tungstenite::tungstenite::Message;
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use dashmap::DashMap;
use uuid::Uuid;
use chrono::Utc;
use tokio::sync::broadcast;

type Tx = broadcast::Sender<String>;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ChatMessage {
    id: String,
    from: String,
    to: String,
    content: String,
    timestamp: String,
    status: String, // "sent", "delivered", "seen"
    edited: bool,
    deleted: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
enum WsEvent {
    // Client -> Server
    Join { user_id: String },
    Send { to: String, content: String, temp_id: String },
    Edit { message_id: String, content: String },
    Delete { message_id: String },
    Seen { message_id: String, from: String },
    Typing { to: String },
    StopTyping { to: String },
    GetHistory { with: String },
    GetUsers,

    // Server -> Client
    Joined { user_id: String, online_users: Vec<String> },
    UserOnline { user_id: String },
    UserOffline { user_id: String, last_seen: String },
    NewMessage { message: ChatMessage, temp_id: String },
    MessageDelivered { message_id: String, temp_id: String },
    MessageSeen { message_id: String },
    MessageEdited { message_id: String, content: String },
    MessageDeleted { message_id: String },
    TypingStart { from: String },
    TypingStop { from: String },
    History { messages: Vec<ChatMessage> },
    Users { users: Vec<UserInfo> },
    PendingMessages { messages: Vec<(ChatMessage, String)> },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct UserInfo {
    id: String,
    online: bool,
    last_seen: String,
}

struct AppState {
    // user_id -> broadcast sender
    connections: DashMap<String, Tx>,
    // user_id -> last_seen
    last_seen: DashMap<String, String>,
    // store all messages: id -> message
    messages: DashMap<String, ChatMessage>,
    // offline queue: user_id -> Vec<(message, temp_id)>
    offline_queue: DashMap<String, Vec<(ChatMessage, String)>>,
}

impl AppState {
    fn new() -> Self {
        AppState {
            connections: DashMap::new(),
            last_seen: DashMap::new(),
            messages: DashMap::new(),
            offline_queue: DashMap::new(),
        }
    }

    fn is_online(&self, user_id: &str) -> bool {
        self.connections.contains_key(user_id)
    }

    fn send_to_user(&self, user_id: &str, event: &WsEvent) -> bool {
        if let Some(tx) = self.connections.get(user_id) {
            if let Ok(json) = serde_json::to_string(event) {
                let _ = tx.send(json);
                return true;
            }
        }
        false
    }

    fn queue_for_offline(&self, user_id: &str, msg: ChatMessage, temp_id: String) {
        self.offline_queue
            .entry(user_id.to_string())
            .or_insert_with(Vec::new)
            .push((msg, temp_id));
    }

    fn get_history(&self, user_a: &str, user_b: &str) -> Vec<ChatMessage> {
        let mut msgs: Vec<ChatMessage> = self.messages.iter()
            .filter(|e| {
                let m = e.value();
                (m.from == user_a && m.to == user_b) || (m.from == user_b && m.to == user_a)
            })
            .map(|e| e.value().clone())
            .collect();
        msgs.sort_by(|a, b| a.timestamp.cmp(&b.timestamp));
        msgs
    }
}

#[tokio::main]
async fn main() {
    let state = Arc::new(AppState::new());
    let addr = "0.0.0.0:8080";
    let listener = TcpListener::bind(addr).await.expect("Failed to bind");
    println!("✅ Chat WebSocket server running on ws://{}", addr);

    while let Ok((stream, addr)) = listener.accept().await {
        println!("New connection from: {}", addr);
        let state = state.clone();
        tokio::spawn(handle_connection(stream, state));
    }
}

async fn handle_connection(
    stream: tokio::net::TcpStream,
    state: Arc<AppState>,
) {
    let ws_stream = match accept_async(stream).await {
        Ok(ws) => ws,
        Err(e) => { eprintln!("WebSocket handshake error: {}", e); return; }
    };

    let (mut ws_sender, mut ws_receiver) = ws_stream.split();
    let (tx, mut rx) = broadcast::channel::<String>(100);

    let mut current_user: Option<String> = None;

    // Spawn task to forward broadcast messages to this websocket
    let send_task = tokio::spawn(async move {
        while let Ok(msg) = rx.recv().await {
            if ws_sender.send(Message::Text(msg)).await.is_err() {
                break;
            }
        }
    });

    while let Some(Ok(msg)) = ws_receiver.next().await {
        if let Message::Text(text) = msg {
            let event: WsEvent = match serde_json::from_str(&text) {
                Ok(e) => e,
                Err(e) => { eprintln!("Parse error: {}", e); continue; }
            };

            match event {
                WsEvent::Join { user_id } => {
                    current_user = Some(user_id.clone());
                    state.connections.insert(user_id.clone(), tx.clone());
                    state.last_seen.insert(user_id.clone(), Utc::now().to_rfc3339());

                    // Notify all online users
                    let online_users: Vec<String> = state.connections.iter()
                        .map(|e| e.key().clone())
                        .collect();

                    // Send joined event to this user
                    let joined = WsEvent::Joined { user_id: user_id.clone(), online_users: online_users.clone() };
                    if let Ok(json) = serde_json::to_string(&joined) { let _ = tx.send(json); }

                    // Send pending offline messages
                    if let Some((_, queue)) = state.offline_queue.remove(&user_id) {
                        if !queue.is_empty() {
                            let pending = WsEvent::PendingMessages { messages: queue.clone() };
                            if let Ok(json) = serde_json::to_string(&pending) { let _ = tx.send(json); }
                        }
                    }

                    // Notify others user is online
                    let online_event = WsEvent::UserOnline { user_id: user_id.clone() };
                    if let Ok(json) = serde_json::to_string(&online_event) {
                        for entry in state.connections.iter() {
                            if *entry.key() != user_id {
                                let _ = entry.value().send(json.clone());
                            }
                        }
                    }
                }

                WsEvent::Send { to, content, temp_id } => {
                    if let Some(from) = &current_user {
                        let msg = ChatMessage {
                            id: Uuid::new_v4().to_string(),
                            from: from.clone(),
                            to: to.clone(),
                            content,
                            timestamp: Utc::now().to_rfc3339(),
                            status: "sent".to_string(),
                            edited: false,
                            deleted: false,
                        };

                        state.messages.insert(msg.id.clone(), msg.clone());

                        // Send delivered ack to sender
                        let ack = WsEvent::MessageDelivered { message_id: msg.id.clone(), temp_id: temp_id.clone() };
                        if let Ok(json) = serde_json::to_string(&ack) { let _ = tx.send(json); }

                        // Send to recipient
                        let new_msg = WsEvent::NewMessage { message: msg.clone(), temp_id: temp_id.clone() };
                        if !state.send_to_user(&to, &new_msg) {
                            // Recipient offline - queue it
                            state.queue_for_offline(&to, msg, temp_id);
                        }
                    }
                }

                WsEvent::Edit { message_id, content } => {
                    if let Some(mut entry) = state.messages.get_mut(&message_id) {
                        let to = entry.to.clone();
                        let from = entry.from.clone();
                        entry.content = content.clone();
                        entry.edited = true;
                        drop(entry);

                        let edited = WsEvent::MessageEdited { message_id: message_id.clone(), content: content.clone() };
                        if let Ok(json) = serde_json::to_string(&edited) {
                            let _ = tx.send(json.clone());
                            if let Some(rtx) = state.connections.get(&to) { let _ = rtx.send(json.clone()); }
                            if let Some(rtx) = state.connections.get(&from) { let _ = rtx.send(json); }
                        }
                    }
                }

                WsEvent::Delete { message_id } => {
                    if let Some(mut entry) = state.messages.get_mut(&message_id) {
                        let to = entry.to.clone();
                        let from = entry.from.clone();
                        entry.deleted = true;
                        entry.content = "This message was deleted".to_string();
                        drop(entry);

                        let deleted = WsEvent::MessageDeleted { message_id: message_id.clone() };
                        if let Ok(json) = serde_json::to_string(&deleted) {
                            let _ = tx.send(json.clone());
                            if let Some(rtx) = state.connections.get(&to) { let _ = rtx.send(json.clone()); }
                            if let Some(rtx) = state.connections.get(&from) { let _ = rtx.send(json); }
                        }
                    }
                }

                WsEvent::Seen { message_id, from } => {
                    if let Some(mut entry) = state.messages.get_mut(&message_id) {
                        entry.status = "seen".to_string();
                        let sender = entry.from.clone();
                        drop(entry);

                        let seen = WsEvent::MessageSeen { message_id: message_id.clone() };
                        if let Ok(json) = serde_json::to_string(&seen) {
                            let _ = tx.send(json.clone());
                            if let Some(rtx) = state.connections.get(&sender) { let _ = rtx.send(json); }
                        }
                    }
                }

                WsEvent::Typing { to } => {
                    if let Some(from) = &current_user {
                        let evt = WsEvent::TypingStart { from: from.clone() };
                        state.send_to_user(&to, &evt);
                    }
                }

                WsEvent::StopTyping { to } => {
                    if let Some(from) = &current_user {
                        let evt = WsEvent::TypingStop { from: from.clone() };
                        state.send_to_user(&to, &evt);
                    }
                }

                WsEvent::GetHistory { with } => {
                    if let Some(user) = &current_user {
                        let messages = state.get_history(user, &with);
                        let history = WsEvent::History { messages };
                        if let Ok(json) = serde_json::to_string(&history) { let _ = tx.send(json); }
                    }
                }

                WsEvent::GetUsers => {
                    let users: Vec<UserInfo> = state.last_seen.iter().map(|e| {
                        let id = e.key().clone();
                        let online = state.is_online(&id);
                        UserInfo { id, online, last_seen: e.value().clone() }
                    }).collect();
                    let evt = WsEvent::Users { users };
                    if let Ok(json) = serde_json::to_string(&evt) { let _ = tx.send(json); }
                }

                _ => {}
            }
        }
    }

    // User disconnected
    if let Some(user_id) = current_user {
        state.connections.remove(&user_id);
        let last_seen = Utc::now().to_rfc3339();
        state.last_seen.insert(user_id.clone(), last_seen.clone());

        let offline = WsEvent::UserOffline { user_id: user_id.clone(), last_seen };
        if let Ok(json) = serde_json::to_string(&offline) {
            for entry in state.connections.iter() {
                let _ = entry.value().send(json.clone());
            }
        }
        println!("User {} disconnected", user_id);
    }

    send_task.abort();
}
