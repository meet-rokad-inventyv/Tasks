use crate::auth::{create_token, extract_token};
use crate::errors::AppError;
use crate::models::{AuthResponse, LoginRequest, RegisterRequest, UpdateProfileRequest, UserPublic};
use actix_web::{get, post, put, web, HttpRequest, HttpResponse};
use bcrypt::{hash, verify, DEFAULT_COST};
use chrono::Utc;
use uuid::Uuid;

#[post("/api/auth/register")]
pub async fn register(
    pool: web::Data<sqlx::SqlitePool>,
    body: web::Json<RegisterRequest>,
) -> Result<HttpResponse, AppError> {
    if body.username.len() < 3 {
        return Err(AppError::BadRequest("Username must be at least 3 characters".into()));
    }
    if body.password.len() < 6 {
        return Err(AppError::BadRequest("Password must be at least 6 characters".into()));
    }

    // Check existing
    let exists: Option<String> = sqlx::query_scalar(
        "SELECT id FROM users WHERE email = ? OR username = ?",
    )
    .bind(&body.email)
    .bind(&body.username)
    .fetch_optional(pool.get_ref())
    .await?;

    if exists.is_some() {
        return Err(AppError::BadRequest("Email or username already taken".into()));
    }

    let id = Uuid::new_v4().to_string();
    let password_hash = hash(&body.password, DEFAULT_COST)
        .map_err(|_| AppError::InternalError("Failed to hash password".into()))?;

    sqlx::query(
        "INSERT INTO users (id, username, email, password_hash, about, created_at)
         VALUES (?, ?, ?, ?, 'Hey there! I am using ChatApp.', ?)",
    )
    .bind(&id)
    .bind(&body.username)
    .bind(&body.email)
    .bind(&password_hash)
    .bind(Utc::now())
    .execute(pool.get_ref())
    .await?;

    let user = sqlx::query_as::<_, crate::models::User>(
        "SELECT * FROM users WHERE id = ?",
    )
    .bind(&id)
    .fetch_one(pool.get_ref())
    .await?;

    let token = create_token(&id)?;

    Ok(HttpResponse::Created().json(AuthResponse {
        token,
        user: user.into(),
    }))
}

#[post("/api/auth/login")]
pub async fn login(
    pool: web::Data<sqlx::SqlitePool>,
    body: web::Json<LoginRequest>,
) -> Result<HttpResponse, AppError> {
    let user = sqlx::query_as::<_, crate::models::User>(
        "SELECT * FROM users WHERE email = ?",
    )
    .bind(&body.email)
    .fetch_optional(pool.get_ref())
    .await?
    .ok_or_else(|| AppError::Unauthorized("Invalid credentials".into()))?;

    let valid = verify(&body.password, &user.password_hash)
        .map_err(|_| AppError::InternalError("Password verify error".into()))?;

    if !valid {
        return Err(AppError::Unauthorized("Invalid credentials".into()));
    }

    let token = create_token(&user.id)?;
    Ok(HttpResponse::Ok().json(AuthResponse { token, user: user.into() }))
}

#[get("/api/auth/me")]
pub async fn get_profile(
    req: HttpRequest,
    pool: web::Data<sqlx::SqlitePool>,
) -> Result<HttpResponse, AppError> {
    let claims = extract_token(&req)?;
    let user = sqlx::query_as::<_, crate::models::User>("SELECT * FROM users WHERE id = ?")
        .bind(&claims.sub)
        .fetch_one(pool.get_ref())
        .await?;

    Ok(HttpResponse::Ok().json(UserPublic::from(user)))
}

#[put("/api/auth/profile")]
pub async fn update_profile(
    req: HttpRequest,
    pool: web::Data<sqlx::SqlitePool>,
    body: web::Json<UpdateProfileRequest>,
) -> Result<HttpResponse, AppError> {
    let claims = extract_token(&req)?;

    if let Some(ref username) = body.username {
        sqlx::query("UPDATE users SET username = ? WHERE id = ?")
            .bind(username)
            .bind(&claims.sub)
            .execute(pool.get_ref())
            .await?;
    }
    if let Some(ref about) = body.about {
        sqlx::query("UPDATE users SET about = ? WHERE id = ?")
            .bind(about)
            .bind(&claims.sub)
            .execute(pool.get_ref())
            .await?;
    }
    if let Some(ref avatar_url) = body.avatar_url {
        sqlx::query("UPDATE users SET avatar_url = ? WHERE id = ?")
            .bind(avatar_url)
            .bind(&claims.sub)
            .execute(pool.get_ref())
            .await?;
    }

    let user = sqlx::query_as::<_, crate::models::User>("SELECT * FROM users WHERE id = ?")
        .bind(&claims.sub)
        .fetch_one(pool.get_ref())
        .await?;

    Ok(HttpResponse::Ok().json(UserPublic::from(user)))
}
