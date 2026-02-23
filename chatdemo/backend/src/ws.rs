use crate::auth::verify_token;
use crate::models::WsMessage;
use actix_web::{get, web, HttpRequest, HttpResponse};
use actix_ws::AggregatedMessage;
use chrono::Utc;
use dashmap::DashMap;
use futures_util::StreamExt;
use std::sync::Arc;
use tokio::sync::broadcast;

pub type UserId = String;
pub type Sender = broadcast::Sender<String>;

#[derive(Clone)]
pub struct WsState {
    pub connections: Arc<DashMap<UserId, Sender>>,
}

impl WsState {
    pub fn new() -> Self {
        WsState {
            connections: Arc::new(DashMap::new()),
        }
    }

    pub fn send_to_user(&self, user_id: &str, msg: &WsMessage) {
        if let Some(sender) = self.connections.get(user_id) {
            let json = serde_json::to_string(msg).unwrap_or_default();
            let _ = sender.send(json);
        }
    }

    pub fn broadcast_to_users(&self, user_ids: &[String], msg: &WsMessage) {
        let json = serde_json::to_string(msg).unwrap_or_default();
        for uid in user_ids {
            if let Some(sender) = self.connections.get(uid.as_str()) {
                let _ = sender.send(json.clone());
            }
        }
    }

    pub fn is_online(&self, user_id: &str) -> bool {
        self.connections.contains_key(user_id)
    }
}

#[get("/ws")]
pub async fn ws_handler(
    req: HttpRequest,
    stream: web::Payload,
    ws_state: web::Data<WsState>,
    pool: web::Data<sqlx::SqlitePool>,
) -> Result<HttpResponse, actix_web::Error> {
    // Extract token from query param
    let query = req.query_string();
    let token = query
        .split('&')
        .find_map(|pair| {
            let mut parts = pair.splitn(2, '=');
            if parts.next() == Some("token") {
                parts.next()
            } else {
                None
            }
        })
        .unwrap_or("");

    let claims = match verify_token(token) {
        Ok(c) => c,
        Err(_) => return Ok(HttpResponse::Unauthorized().finish()),
    };

    let user_id = claims.sub.clone();
    let (response, mut session, msg_stream) = actix_ws::handle(&req, stream)?;

    let (tx, mut rx) = broadcast::channel::<String>(100);
    ws_state.connections.insert(user_id.clone(), tx.clone());

    // Mark user online
    let _ = sqlx::query("UPDATE users SET is_online = 1, last_seen = CURRENT_TIMESTAMP WHERE id = ?")
        .bind(&user_id)
        .execute(pool.get_ref())
        .await;

    // Get user's chat members to notify
    let chat_members: Vec<String> = sqlx::query_scalar(
        "SELECT DISTINCT cm2.user_id FROM chat_members cm1
         JOIN chat_members cm2 ON cm1.chat_id = cm2.chat_id
         WHERE cm1.user_id = ? AND cm2.user_id != ?",
    )
    .bind(&user_id)
    .bind(&user_id)
    .fetch_all(pool.get_ref())
    .await
    .unwrap_or_default();

    ws_state.broadcast_to_users(
        &chat_members,
        &WsMessage::UserOnline {
            user_id: user_id.clone(),
        },
    );

    let ws_state_clone = ws_state.clone();
    let user_id_clone = user_id.clone();
    let pool_clone = pool.clone();

    // Spawn receive from broadcast channel → send to ws
    let mut session_clone = session.clone();
    tokio::spawn(async move {
        while let Ok(msg) = rx.recv().await {
            if session_clone.text(msg).await.is_err() {
                break;
            }
        }
    });

    // Spawn receive from ws → handle messages
    tokio::spawn(async move {
        let mut stream = msg_stream.aggregate_continuations().max_continuation_size(2_usize.pow(20));

        while let Some(Ok(msg)) = stream.next().await {
            match msg {
                AggregatedMessage::Text(text) => {
                    if let Ok(ws_msg) = serde_json::from_str::<WsMessage>(&text) {
                        match ws_msg {
                            WsMessage::Ping => {
                                let pong = serde_json::to_string(&WsMessage::Pong).unwrap();
                                let _ = session.text(pong).await;
                            }
                            WsMessage::UserTyping { user_id: _, chat_id, is_typing } => {
                                // Broadcast typing to chat members
                                let members: Vec<String> = sqlx::query_scalar(
                                    "SELECT user_id FROM chat_members WHERE chat_id = ? AND user_id != ?",
                                )
                                .bind(&chat_id)
                                .bind(&user_id_clone)
                                .fetch_all(pool_clone.get_ref())
                                .await
                                .unwrap_or_default();

                                ws_state_clone.broadcast_to_users(
                                    &members,
                                    &WsMessage::UserTyping {
                                        user_id: user_id_clone.clone(),
                                        chat_id,
                                        is_typing,
                                    },
                                );
                            }
                            _ => {}
                        }
                    }
                }
                AggregatedMessage::Close(_) => break,
                _ => {}
            }
        }

        // Cleanup: mark offline
        ws_state_clone.connections.remove(&user_id_clone);
        let last_seen = Utc::now();
        let _ = sqlx::query(
            "UPDATE users SET is_online = 0, last_seen = ? WHERE id = ?",
        )
        .bind(last_seen)
        .bind(&user_id_clone)
        .execute(pool_clone.get_ref())
        .await;

        // Notify contacts
        let chat_members: Vec<String> = sqlx::query_scalar(
            "SELECT DISTINCT cm2.user_id FROM chat_members cm1
             JOIN chat_members cm2 ON cm1.chat_id = cm2.chat_id
             WHERE cm1.user_id = ? AND cm2.user_id != ?",
        )
        .bind(&user_id_clone)
        .bind(&user_id_clone)
        .fetch_all(pool_clone.get_ref())
        .await
        .unwrap_or_default();

        ws_state_clone.broadcast_to_users(
            &chat_members,
            &WsMessage::UserOffline {
                user_id: user_id_clone.clone(),
                last_seen,
            },
        );
    });

    Ok(response)
}
