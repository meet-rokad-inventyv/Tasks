use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct User {
    pub id: String,
    pub username: String,
    pub email: String,
    #[serde(skip_serializing)]
    pub password_hash: String,
    pub avatar_url: Option<String>,
    pub about: Option<String>,
    pub last_seen: Option<DateTime<Utc>>,
    pub is_online: bool,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserPublic {
    pub id: String,
    pub username: String,
    pub email: String,
    pub avatar_url: Option<String>,
    pub about: Option<String>,
    pub last_seen: Option<DateTime<Utc>>,
    pub is_online: bool,
}

impl From<User> for UserPublic {
    fn from(u: User) -> Self {
        UserPublic {
            id: u.id,
            username: u.username,
            email: u.email,
            avatar_url: u.avatar_url,
            about: u.about,
            last_seen: u.last_seen,
            is_online: u.is_online,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct Chat {
    pub id: String,
    pub name: Option<String>,
    pub is_group: bool,
    pub avatar_url: Option<String>,
    pub created_by: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct ChatMember {
    pub chat_id: String,
    pub user_id: String,
    pub joined_at: DateTime<Utc>,
    pub is_admin: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct Message {
    pub id: String,
    pub chat_id: String,
    pub sender_id: String,
    pub content: Option<String>,
    pub message_type: String, // text, image, file, audio
    pub file_url: Option<String>,
    pub reply_to_id: Option<String>,
    pub is_edited: bool,
    pub is_deleted: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct MessageStatus {
    pub message_id: String,
    pub user_id: String,
    pub status: String, // sent, delivered, seen
    pub updated_at: DateTime<Utc>,
}

// Request/Response DTOs
#[derive(Debug, Deserialize)]
pub struct RegisterRequest {
    pub username: String,
    pub email: String,
    pub password: String,
}

#[derive(Debug, Deserialize)]
pub struct LoginRequest {
    pub email: String,
    pub password: String,
}

#[derive(Debug, Serialize)]
pub struct AuthResponse {
    pub token: String,
    pub user: UserPublic,
}

#[derive(Debug, Deserialize)]
pub struct SendMessageRequest {
    pub content: Option<String>,
    pub message_type: Option<String>,
    pub file_url: Option<String>,
    pub reply_to_id: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct EditMessageRequest {
    pub content: String,
}

#[derive(Debug, Deserialize)]
pub struct CreateChatRequest {
    pub member_ids: Vec<String>,
    pub name: Option<String>,
    pub is_group: Option<bool>,
}

#[derive(Debug, Deserialize)]
pub struct SearchQuery {
    pub q: String,
}

#[derive(Debug, Deserialize)]
pub struct UpdateProfileRequest {
    pub username: Option<String>,
    pub about: Option<String>,
    pub avatar_url: Option<String>,
}

#[derive(Debug, Serialize, Clone)]
pub struct ChatWithDetails {
    pub id: String,
    pub name: Option<String>,
    pub is_group: bool,
    pub avatar_url: Option<String>,
    pub created_at: DateTime<Utc>,
    pub members: Vec<UserPublic>,
    pub last_message: Option<MessageWithSender>,
    pub unread_count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MessageWithSender {
    pub id: String,
    pub chat_id: String,
    pub sender: UserPublic,
    pub content: Option<String>,
    pub message_type: String,
    pub file_url: Option<String>,
    pub reply_to: Option<Box<MessageWithSender>>,
    pub is_edited: bool,
    pub is_deleted: bool,
    pub statuses: Vec<MessageStatusInfo>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MessageStatusInfo {
    pub user_id: String,
    pub status: String,
    pub updated_at: DateTime<Utc>,
}

// WebSocket message types
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", content = "data")]
pub enum WsMessage {
    NewMessage(MessageWithSender),
    MessageEdited { message_id: String, content: String, chat_id: String },
    MessageDeleted { message_id: String, chat_id: String },
    MessageStatus { message_id: String, user_id: String, status: String, chat_id: String },
    UserOnline { user_id: String },
    UserOffline { user_id: String, last_seen: DateTime<Utc> },
    UserTyping { user_id: String, chat_id: String, is_typing: bool },
    Ping,
    Pong,
}
