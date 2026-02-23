use crate::auth::extract_token;
use crate::errors::AppError;
use crate::models::{Chat, ChatMember, ChatWithDetails, CreateChatRequest, MessageWithSender, UserPublic};
use actix_web::{get, post, web, HttpRequest, HttpResponse};
use chrono::Utc;
use uuid::Uuid;

async fn get_chat_details(
    pool: &sqlx::SqlitePool,
    chat_id: &str,
    current_user_id: &str,
) -> Result<ChatWithDetails, AppError> {
    let chat = sqlx::query_as::<_, Chat>("SELECT * FROM chats WHERE id = ?")
        .bind(chat_id)
        .fetch_one(pool)
        .await?;

    let members_raw = sqlx::query_as::<_, crate::models::User>(
        "SELECT u.* FROM users u
         JOIN chat_members cm ON u.id = cm.user_id
         WHERE cm.chat_id = ?",
    )
    .bind(chat_id)
    .fetch_all(pool)
    .await?;

    let members: Vec<UserPublic> = members_raw.into_iter().map(|u| u.into()).collect();

    // Last message
    let last_message = get_last_message(pool, chat_id).await?;

    // Unread count
    let unread_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM messages m
         LEFT JOIN message_statuses ms ON m.id = ms.message_id AND ms.user_id = ?
         WHERE m.chat_id = ? AND m.sender_id != ? AND m.is_deleted = 0
         AND (ms.status IS NULL OR ms.status != 'seen')",
    )
    .bind(current_user_id)
    .bind(chat_id)
    .bind(current_user_id)
    .fetch_one(pool)
    .await
    .unwrap_or(0);

    Ok(ChatWithDetails {
        id: chat.id,
        name: chat.name,
        is_group: chat.is_group,
        avatar_url: chat.avatar_url,
        created_at: chat.created_at,
        members,
        last_message,
        unread_count,
    })
}

async fn get_last_message(
    pool: &sqlx::SqlitePool,
    chat_id: &str,
) -> Result<Option<MessageWithSender>, AppError> {
    let msg = sqlx::query_as::<_, crate::models::Message>(
        "SELECT * FROM messages WHERE chat_id = ? AND is_deleted = 0
         ORDER BY created_at DESC LIMIT 1",
    )
    .bind(chat_id)
    .fetch_optional(pool)
    .await?;

    if let Some(m) = msg {
        let sender = sqlx::query_as::<_, crate::models::User>("SELECT * FROM users WHERE id = ?")
            .bind(&m.sender_id)
            .fetch_one(pool)
            .await?;

        let statuses = sqlx::query_as::<_, crate::models::MessageStatus>(
            "SELECT * FROM message_statuses WHERE message_id = ?",
        )
        .bind(&m.id)
        .fetch_all(pool)
        .await?;

        let status_infos = statuses.into_iter().map(|s| crate::models::MessageStatusInfo {
            user_id: s.user_id,
            status: s.status,
            updated_at: s.updated_at,
        }).collect();

        Ok(Some(MessageWithSender {
            id: m.id,
            chat_id: m.chat_id,
            sender: sender.into(),
            content: m.content,
            message_type: m.message_type,
            file_url: m.file_url,
            reply_to: None,
            is_edited: m.is_edited,
            is_deleted: m.is_deleted,
            statuses: status_infos,
            created_at: m.created_at,
            updated_at: m.updated_at,
        }))
    } else {
        Ok(None)
    }
}

#[get("/api/chats")]
pub async fn get_chats(
    req: HttpRequest,
    pool: web::Data<sqlx::SqlitePool>,
) -> Result<HttpResponse, AppError> {
    let claims = extract_token(&req)?;

    let chat_ids: Vec<String> = sqlx::query_scalar(
        "SELECT chat_id FROM chat_members WHERE user_id = ?",
    )
    .bind(&claims.sub)
    .fetch_all(pool.get_ref())
    .await?;

    let mut chats = Vec::new();
    for chat_id in &chat_ids {
        if let Ok(chat) = get_chat_details(pool.get_ref(), chat_id, &claims.sub).await {
            chats.push(chat);
        }
    }

    // Sort by last message time
    chats.sort_by(|a, b| {
        let ta = a.last_message.as_ref().map(|m| m.created_at).unwrap_or(a.created_at);
        let tb = b.last_message.as_ref().map(|m| m.created_at).unwrap_or(b.created_at);
        tb.cmp(&ta)
    });

    Ok(HttpResponse::Ok().json(chats))
}

#[post("/api/chats")]
pub async fn create_chat(
    req: HttpRequest,
    pool: web::Data<sqlx::SqlitePool>,
    body: web::Json<CreateChatRequest>,
) -> Result<HttpResponse, AppError> {
    let claims = extract_token(&req)?;

    let is_group = body.is_group.unwrap_or(false);

    // For 1:1 chats, check if already exists
    if !is_group && body.member_ids.len() == 1 {
        let other_id = &body.member_ids[0];
        let existing: Option<String> = sqlx::query_scalar(
            "SELECT cm1.chat_id FROM chat_members cm1
             JOIN chat_members cm2 ON cm1.chat_id = cm2.chat_id
             JOIN chats c ON c.id = cm1.chat_id
             WHERE cm1.user_id = ? AND cm2.user_id = ? AND c.is_group = 0",
        )
        .bind(&claims.sub)
        .bind(other_id)
        .fetch_optional(pool.get_ref())
        .await?;

        if let Some(chat_id) = existing {
            let chat = get_chat_details(pool.get_ref(), &chat_id, &claims.sub).await?;
            return Ok(HttpResponse::Ok().json(chat));
        }
    }

    let chat_id = Uuid::new_v4().to_string();
    let now = Utc::now();

    sqlx::query(
        "INSERT INTO chats (id, name, is_group, created_by, created_at) VALUES (?, ?, ?, ?, ?)",
    )
    .bind(&chat_id)
    .bind(&body.name)
    .bind(is_group)
    .bind(&claims.sub)
    .bind(now)
    .execute(pool.get_ref())
    .await?;

    // Add creator
    sqlx::query(
        "INSERT INTO chat_members (chat_id, user_id, joined_at, is_admin) VALUES (?, ?, ?, 1)",
    )
    .bind(&chat_id)
    .bind(&claims.sub)
    .bind(now)
    .execute(pool.get_ref())
    .await?;

    // Add other members
    for member_id in &body.member_ids {
        sqlx::query(
            "INSERT OR IGNORE INTO chat_members (chat_id, user_id, joined_at, is_admin) VALUES (?, ?, ?, 0)",
        )
        .bind(&chat_id)
        .bind(member_id)
        .bind(now)
        .execute(pool.get_ref())
        .await?;
    }

    let chat = get_chat_details(pool.get_ref(), &chat_id, &claims.sub).await?;
    Ok(HttpResponse::Created().json(chat))
}

#[get("/api/chats/{chat_id}")]
pub async fn get_chat(
    req: HttpRequest,
    pool: web::Data<sqlx::SqlitePool>,
    path: web::Path<String>,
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

    let chat = get_chat_details(pool.get_ref(), &chat_id, &claims.sub).await?;
    Ok(HttpResponse::Ok().json(chat))
}
