use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        Path, State,
    },
    routing::get,
    Router,
};
use futures::{SinkExt, StreamExt};
use std::{
    collections::HashMap,
    net::SocketAddr,
    sync::{Arc, Mutex},
};

type Clients = Arc<Mutex<HashMap<String, tokio::sync::mpsc::UnboundedSender<Message>>>>;

async fn ws_handler(
    ws: WebSocketUpgrade,
    Path(user_id): Path<String>,
    State(clients): State<Clients>,
) -> impl axum::response::IntoResponse {
    ws.on_upgrade(move |socket| handle_socket(socket, user_id, clients))
}

async fn handle_socket(socket: WebSocket, user_id: String, clients: Clients) {
    let (mut sender, mut receiver) = socket.split();
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();

    clients.lock().unwrap().insert(user_id.clone(), tx);

    println!("User connected: {}", user_id);

    // Send task
    let send_task = tokio::spawn(async move {
        while let Some(msg) = rx.recv().await {
            sender.send(msg).await.unwrap();
        }
    });

    // Receive messages
    while let Some(Ok(Message::Text(text))) = receiver.next().await {
        let msg: serde_json::Value = serde_json::from_str(&text).unwrap();

        let to = msg["to"].as_str().unwrap_or("");

        if let Some(target) = clients.lock().unwrap().get(to) {
            target.send(Message::Text(text)).unwrap();
        }
    }

    clients.lock().unwrap().remove(&user_id);
    println!("User disconnected: {}", user_id);

    send_task.abort();
}

#[tokio::main]
async fn main() {
    let clients: Clients = Arc::new(Mutex::new(HashMap::new()));

    let app = Router::new()
        .route("/ws/:user_id", get(ws_handler))
        .with_state(clients);

    let addr = SocketAddr::from(([127, 0, 0, 1], 3000));
    println!("Server running at ws://{}", addr);

    axum::serve(tokio::net::TcpListener::bind(addr).await.unwrap(), app)
        .await
        .unwrap();
}