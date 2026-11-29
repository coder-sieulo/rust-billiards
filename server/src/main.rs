mod rooms;
mod table;

use std::{env, error::Error, net::SocketAddr};

use axum::{
    Json, Router,
    extract::State,
    http::StatusCode,
    routing::{get, post},
};
use serde::{Deserialize, Serialize};
use tower_http::services::ServeDir;

#[derive(Clone)]
struct AppState {
    http: reqwest::Client,
    discord: Option<DiscordCredentials>,
    rooms: rooms::Rooms,
}

#[derive(Clone)]
struct DiscordCredentials {
    client_id: String,
    client_secret: String,
    bot_token: Option<String>,
}

#[derive(Serialize)]
struct PublicConfig {
    client_id: String,
    multiplayer: bool,
}

#[derive(Deserialize)]
struct AuthorizationCode {
    code: String,
}

#[derive(Deserialize, Serialize)]
struct AccessToken {
    access_token: String,
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let discord = match (
        env::var("DISCORD_CLIENT_ID").ok(),
        env::var("DISCORD_CLIENT_SECRET").ok(),
    ) {
        (Some(client_id), Some(client_secret))
            if !client_id.is_empty() && !client_secret.is_empty() =>
        {
            Some(DiscordCredentials {
                client_id,
                client_secret,
                bot_token: env::var("DISCORD_BOT_TOKEN")
                    .ok()
                    .filter(|value| !value.is_empty()),
            })
        }
        (None, None) => None,
        _ => return Err("Configure both DISCORD_CLIENT_ID and DISCORD_CLIENT_SECRET".into()),
    };
    let state = AppState {
        http: reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(10))
            .build()?,
        discord,
        rooms: Default::default(),
    };
    let address: SocketAddr = env::var("BIND_ADDR")
        .unwrap_or_else(|_| "127.0.0.1:8080".into())
        .parse()?;
    let dist = env::var("CLIENT_DIST").unwrap_or_else(|_| "client/dist".into());
    let app = Router::new()
        .route("/health", get(|| async { StatusCode::NO_CONTENT }))
        .route("/ws", get(rooms::upgrade))
        .route("/api/config", get(public_config))
        .route("/api/token", post(exchange_code))
        .fallback_service(ServeDir::new(dist))
        .with_state(state);
    let listener = tokio::net::TcpListener::bind(address).await?;
    println!("Listening on http://{}", listener.local_addr()?);
    axum::serve(listener, app).await?;
    Ok(())
}

async fn exchange_code(
    State(state): State<AppState>,
    Json(input): Json<AuthorizationCode>,
) -> Result<
    (
        [(axum::http::HeaderName, &'static str); 1],
        Json<AccessToken>,
    ),
    StatusCode,
> {
    if input.code.is_empty() || input.code.len() > 1024 {
        return Err(StatusCode::BAD_REQUEST);
    }
    let discord = state.discord.ok_or(StatusCode::SERVICE_UNAVAILABLE)?;
    let response = state
        .http
        .post("https://discord.com/api/v10/oauth2/token")
        .form(&[
            ("client_id", discord.client_id.as_str()),
            ("client_secret", discord.client_secret.as_str()),
            ("grant_type", "authorization_code"),
            ("code", input.code.as_str()),
        ])
        .send()
        .await
        .map_err(|_| StatusCode::BAD_GATEWAY)?;
    match response.status() {
        StatusCode::OK => {}
        StatusCode::BAD_REQUEST => return Err(StatusCode::BAD_REQUEST),
        _ => return Err(StatusCode::BAD_GATEWAY),
    }
    let token = response.json().await.map_err(|_| StatusCode::BAD_GATEWAY)?;
    Ok((
        [(axum::http::header::CACHE_CONTROL, "no-store")],
        Json(token),
    ))
}

async fn public_config(State(state): State<AppState>) -> Result<Json<PublicConfig>, StatusCode> {
    let discord = state.discord.ok_or(StatusCode::SERVICE_UNAVAILABLE)?;
    Ok(Json(PublicConfig {
        client_id: discord.client_id,
        multiplayer: discord.bot_token.is_some(),
    }))
}
