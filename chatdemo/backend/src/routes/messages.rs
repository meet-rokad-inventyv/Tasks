use crate::auth::extract_token;
use crate::errors::AppError;
use crate::models::{
    EditMessageRequest, Message, MessageStatusInfo, MessageWithSender, SendMessageRequest, WsMessage,
};
use crate::ws::WsState;
use actix_web::{delete, get, post, put, web, HttpRequest, HttpResponse};
use chrono::Utc;
use serde::Deserialize;
use uuid::Uuid;

async fn build_message_with_sender(
    pool: &sqlx::SqlitePool,
    msg: &Message,
) -> Result<MessageWithSender, AppError> {
    let sender = sqlx::query_as::<_, crate::models::User>("SELECT * FROM users WHERE id = ?")
        .bind(&msg.sender_id)
        .fetch_one(pool)
        .await?;

    let statuses = sqlx::query_as::<_, crate::models::MessageStatus>(
        "SELECT * FROM message_statuses WHERE message_id = ?",
    )
    .bind(&msg.id)
    .fetch_all(pool)
    .await?;

    let status_infos: Vec<MessageStatusInfo> = statuses
        .into_iter()
        .map(|s| MessageStatusInfo {
            user_id: s.user_id,
            status: s.status,
            updated_at: s.updated_at,
        })
        .collect();

    // Build reply_to if exists
    let reply_to = if let Some(ref reply_id) = msg.reply_to_id {
        let reply_msg = sqlx::query_as::<_, Message>("SELECT * FROM messages WHERE id = ?")
            .bind(reply_id)
            .fetch_optional(pool)
            .await?;
        if let Some(r) = reply_msg {
            Some(Box::new(build_message_with_sender(pool, &r).await?))
        } else {
            None
        }
    } else {
        None
    };

    Ok(MessageWithSender {
        id: msg.id.clone(),
        chat_id: msg.chat_id.clone(),
        sender: sender.into(),
        content: msg.content.clone(),
        message_type: msg.message_type.clone(),
        file_url: msg.file_url.clone(),
        reply_to,
        is_edited: msg.is_edited,
        is_deleted: msg.is_deleted,
        statuses: status_infos,
        created_at: msg.created_at,
        updated_at: msg.updated_at,
    })
}

#[derive(Deserialize)]
pub struct PaginationQuery {
    pub before: Option<String>,
    pub limit: Option<i64>,
}

#[get("/api/chats/{chat_id}/messages")]
pub async fn get_messages(
    req: HttpRequest,
    pool: web::Data<sqlx::SqlitePool>,
    path: web::Path<String>,
    query: web::Query<PaginationQuery>,
) -> Result<HttpResponse, AppError> {
    let claims = extract_token(&req)?;
    let chat_id = path.into_inner();
    let limit = query.limit.unwrap_or(50).min(100);

    // Verify membership
    let member: Option<String> = sqlx::query_scalar(
        "SELECT user_id FROM chat_members WHERE chat_id = ? AND user_id = ?",
    )
    .bind(&chat_id)
    .bind(&claims.sub)
    .fetch_optional(pool.get_ref())
    .await?;

    if member.is_none() {
        return Err(AppError::Forbidden("Not a member of this chat".into()));
    }

    let messages = if let Some(ref before) = query.before {
        sqlx::query_as::<_, Message>(
            "SELECT * FROM messages WHERE chat_id = ? AND created_at < (SELECT created_at FROM messages WHERE id = ?)
             ORDER BY created_at DESC LIMIT ?",
        )
        .bind(&chat_id)
        .bind(before)
        .bind(limit)
        .fetch_all(pool.get_ref())
        .await?
    } else {
        sqlx::query_as::<_, Message>(
            "SELECT * FROM messages WHERE chat_id = ? ORDER BY created_at DESC LIMIT ?",
        )
        .bind(&chat_id)
        .bind(limit)
        .fetch_all(pool.get_ref())
        .await?
    };

    let mut result = Vec::new();
    for msg in &messages {
        result.push(build_message_with_sender(pool.get_ref(), msg).await?);
    }
    result.reverse();

    Ok(HttpResponse::Ok().json(result))
}

#[post("/api/chats/{chat_id}/messages")]
pub async fn send_message(
    req: HttpRequest,
    pool: web::Data<sqlx::SqlitePool>,
    ws_state: web::Data<WsState>,
    path: web::Path<String>,
    body: web::Json<SendMessageRequest>,
) -> Result<HttpResponse, AppError> {
    let claims = extract_token(&req)?;
    let chat_id = path.into_inner();

    // Verify membership
    let member: Option<String> = sqlx::query_scalar(
        "SELECT user_id FROM chat_members WHERE chat_id = ? AND user_id = ?",
    )
    .bind(&chat_id)
    .bind(&claims.sub)
    .fetch_optional(pool.get_ref())
    .await?;

    if member.is_none() {
        return Err(AppError::Forbidden("Not a member of this chat".into()));
    }

    if body.content.is_none() && body.file_url.is_none() {
        return Err(AppError::BadRequest("Message must have content or file".into()));
    }

    let msg_id = Uuid::new_v4().to_string();
    let now = Utc::now();
    let msg_type = body.message_type.clone().unwrap_or_else(|| "text".to_string());

    sqlx::query(
        "INSERT INTO messages (id, chat_id, sender_id, content, message_type, file_url, reply_to_id, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&msg_id)
    .bind(&chat_id)
    .bind(&claims.sub)
    .bind(&body.content)
    .bind(&msg_type)
    .bind(&body.file_url)
    .bind(&body.reply_to_id)
    .bind(now)
    .bind(now)
    .execute(pool.get_ref())
    .await?;

    // Create "sent" status for sender
    sqlx::query(
        "INSERT OR REPLACE INTO message_statuses (message_id, user_id, status, updated_at) VALUES (?, ?, 'sent', ?)",
    )
    .bind(&msg_id)
    .bind(&claims.sub)
    .bind(now)
    .execute(pool.get_ref())
    .await?;

    // Get all chat members
    let members: Vec<String> = sqlx::query_scalar(
        "SELECT user_id FROM chat_members WHERE chat_id = ? AND user_id != ?",
    )
    .bind(&chat_id)
    .bind(&claims.sub)
    .fetch_all(pool.get_ref())
    .await?;

    // For each member that is online → delivered; offline → pending delivered
    for member_id in &members {
        let status = if ws_state.is_online(member_id) {
            "delivered"
        } else {
            "sent"
        };

        sqlx::query(
            "INSERT OR REPLACE INTO message_statuses (message_id, user_id, status, updated_at) VALUES (?, ?, ?, ?)",
        )
        .bind(&msg_id)
        .bind(member_id)
        .bind(status)
        .bind(now)
        .execute(pool.get_ref())
        .await?;
    }

    let msg = sqlx::query_as::<_, Message>("SELECT * FROM messages WHERE id = ?")
        .bind(&msg_id)
        .fetch_one(pool.get_ref())
        .await?;

    let msg_with_sender = build_message_with_sender(pool.get_ref(), &msg).await?;

    // Broadcast to all chat members via WS
    let all_members: Vec<String> = sqlx::query_scalar(
        "SELECT user_id FROM chat_members WHERE chat_id = ?",
    )
    .bind(&chat_id)
    .fetch_all(pool.get_ref())
    .await?;

    ws_state.broadcast_to_users(&all_members, &WsMessage::NewMessage(msg_with_sender.clone()));

    Ok(HttpResponse::Created().json(msg_with_sender))
}

#[put("/api/messages/{message_id}")]
pub async fn edit_message(
    req: HttpRequest,
    pool: web::Data<sqlx::SqlitePool>,
    ws_state: web::Data<WsState>,
    path: web::Path<String>,
    body: web::Json<EditMessageRequest>,
) -> Result<HttpResponse, AppError> {
    let claims = extract_token(&req)?;
    let message_id = path.into_inner();

    let msg = sqlx::query_as::<_, Message>("SELECT * FROM messages WHERE id = ?")
        .bind(&message_id)
        .fetch_optional(pool.get_ref())
        .await?
        .ok_or_else(|| AppError::NotFound("Message not found".into()))?;

    if msg.sender_id != claims.sub {
        return Err(AppError::Forbidden("You can only edit your own messages".into()));
    }

    if msg.is_deleted {
        return Err(AppError::BadRequest("Cannot edit a deleted message".into()));
    }

    let now = Utc::now();
    sqlx::query(
        "UPDATE messages SET content = ?, is_edited = 1, updated_at = ? WHERE id = ?",
    )
    .bind(&body.content)
    .bind(now)
    .bind(&message_id)
    .execute(pool.get_ref())
    .await?;

    // Notify members
    let members: Vec<String> = sqlx::query_scalar(
        "SELECT user_id FROM chat_members WHERE chat_id = ?",
    )
    .bind(&msg.chat_id)
    .fetch_all(pool.get_ref())
    .await?;

    ws_state.broadcast_to_users(
        &members,
        &WsMessage::MessageEdited {
            message_id: message_id.clone(),
            content: body.content.clone(),
            chat_id: msg.chat_id.clone(),
        },
    );

    Ok(HttpResponse::Ok().json(serde_json::json!({
        "id": message_id,
        "content": body.content,
        "is_edited": true,
        "updated_at": now
    })))
}

#[delete("/api/messages/{message_id}")]
pub async fn delete_message(
    req: HttpRequest,
    pool: web::Data<sqlx::SqlitePool>,
    ws_state: web::Data<WsState>,
    path: web::Path<String>,
) -> Result<HttpResponse, AppError> {
    let claims = extract_token(&req)?;
    let message_id = path.into_inner();

    let msg = sqlx::query_as::<_, Message>("SELECT * FROM messages WHERE id = ?")
        .bind(&message_id)
        .fetch_optional(pool.get_ref())
        .await?
        .ok_or_else(|| AppError::NotFound("Message not found".into()))?;

    if msg.sender_id != claims.sub {
        return Err(AppError::Forbidden("You can only delete your own messages".into()));
    }

    sqlx::query(
        "UPDATE messages SET is_deleted = 1, content = NULL, updated_at = ? WHERE id = ?",
    )
    .bind(Utc::now())
    .bind(&message_id)
    .execute(pool.get_ref())
    .await?;

    let members: Vec<String> = sqlx::query_scalar(
        "SELECT user_id FROM chat_members WHERE chat_id = ?",
    )
    .bind(&msg.chat_id)
    .fetch_all(pool.get_ref())
    .await?;

    ws_state.broadcast_to_users(
        &members,
        &WsMessage::MessageDeleted {
            message_id: message_id.clone(),
            chat_id: msg.chat_id.clone(),
        },
    );

    Ok(HttpResponse::Ok().json(serde_json::json!({ "ok": true })))
}

#[derive(Deserialize)]
pub struct MarkSeenBody {
    pub message_ids: Vec<String>,
}

#[post("/api/chats/{chat_id}/seen")]
pub async fn mark_seen(
    req: HttpRequest,
    pool: web::Data<sqlx::SqlitePool>,
    ws_state: web::Data<WsState>,
    path: web::Path<String>,
    body: web::Json<MarkSeenBody>,
) -> Result<HttpResponse, AppError> {
    let claims = extract_token(&req)?;
    let chat_id = path.into_inner();
    let now = Utc::now();

    for message_id in &body.message_ids {
        sqlx::query(
            "INSERT OR REPLACE INTO message_statuses (message_id, user_id, status, updated_at) VALUES (?, ?, 'seen', ?)",
        )
        .bind(message_id)
        .bind(&claims.sub)
        .bind(now)
        .execute(pool.get_ref())
        .await?;

        // Get sender of this message
        let sender_id: Option<String> = sqlx::query_scalar(
            "SELECT sender_id FROM messages WHERE id = ?",
        )
        .bind(message_id)
        .fetch_optional(pool.get_ref())
        .await?;

        if let Some(sid) = sender_id {
            ws_state.send_to_user(
                &sid,
                &WsMessage::MessageStatus {
                    message_id: message_id.clone(),
                    user_id: claims.sub.clone(),
                    status: "seen".into(),
                    chat_id: chat_id.clone(),
                },
            );
        }
    }

    Ok(HttpResponse::Ok().json(serde_json::json!({ "ok": true })))
}
