use crate::auth::extract_token;
use crate::errors::AppError;
use crate::models::{SearchQuery, UserPublic};
use actix_web::{get, post, web, HttpRequest, HttpResponse};
use serde::Deserialize;

#[get("/api/users/search")]
pub async fn search_users(
    req: HttpRequest,
    pool: web::Data<sqlx::SqlitePool>,
    query: web::Query<SearchQuery>,
) -> Result<HttpResponse, AppError> {
    let claims = extract_token(&req)?;
    let pattern = format!("%{}%", query.q);

    let users = sqlx::query_as::<_, crate::models::User>(
        "SELECT * FROM users WHERE (username LIKE ? OR email LIKE ?) AND id != ? LIMIT 20",
    )
    .bind(&pattern)
    .bind(&pattern)
    .bind(&claims.sub)
    .fetch_all(pool.get_ref())
    .await?;

    let result: Vec<UserPublic> = users.into_iter().map(|u| u.into()).collect();
    Ok(HttpResponse::Ok().json(result))
}

#[get("/api/users/{user_id}")]
pub async fn get_user(
    req: HttpRequest,
    pool: web::Data<sqlx::SqlitePool>,
    path: web::Path<String>,
) -> Result<HttpResponse, AppError> {
    let _claims = extract_token(&req)?;
    let user_id = path.into_inner();

    let user = sqlx::query_as::<_, crate::models::User>("SELECT * FROM users WHERE id = ?")
        .bind(&user_id)
        .fetch_optional(pool.get_ref())
        .await?
        .ok_or_else(|| AppError::NotFound("User not found".into()))?;

    Ok(HttpResponse::Ok().json(UserPublic::from(user)))
}

#[derive(Deserialize)]
pub struct StatusUpdate {
    pub status: String,
}

#[post("/api/users/status")]
pub async fn update_status(
    req: HttpRequest,
    pool: web::Data<sqlx::SqlitePool>,
    body: web::Json<StatusUpdate>,
) -> Result<HttpResponse, AppError> {
    let claims = extract_token(&req)?;

    sqlx::query("UPDATE users SET about = ? WHERE id = ?")
        .bind(&body.status)
        .bind(&claims.sub)
        .execute(pool.get_ref())
        .await?;

    Ok(HttpResponse::Ok().json(serde_json::json!({ "ok": true })))
}
