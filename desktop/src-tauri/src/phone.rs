//! WebSocket server that phones connect to. One task per connection: it reads control messages
//! and frames, and a writer task drains the hub's outgoing queue for that phone.

use crate::hub::{Hub, Out};
use crate::protocol::{now_ms, FromPhone, ToPhone, PORT, VERSION};
use futures_util::{SinkExt, StreamExt};
use std::sync::Arc;
use std::time::Duration;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;

const PING_EVERY: Duration = Duration::from_secs(2);

pub async fn serve(hub: Arc<Hub>) {
    let listener = match TcpListener::bind(("0.0.0.0", PORT)).await {
        Ok(l) => l,
        Err(e) => {
            eprintln!("mudra: cannot listen on port {PORT}: {e}");
            return;
        }
    };
    loop {
        if let Ok((stream, _)) = listener.accept().await {
            tokio::spawn(handle(hub.clone(), stream));
        }
    }
}

async fn handle(hub: Arc<Hub>, stream: TcpStream) {
    let _ = stream.set_nodelay(true);
    let Ok(ws) = tokio_tungstenite::accept_async(stream).await else { return };
    let (mut sink, mut incoming) = ws.split();
    let (tx, mut rx) = mpsc::unbounded_channel::<Out>();
    let conn = hub.new_conn();

    let writer = tokio::spawn(async move {
        while let Some(out) = rx.recv().await {
            match out {
                Out::Msg(m) => {
                    let Ok(json) = serde_json::to_string(&m) else { continue };
                    if sink.send(Message::Text(json.into())).await.is_err() {
                        break;
                    }
                }
                Out::Close => {
                    let _ = sink.close().await;
                    break;
                }
            }
        }
    });

    let mut device: Option<String> = None;
    let mut ping = tokio::time::interval(PING_EVERY);
    loop {
        tokio::select! {
            msg = incoming.next() => match msg {
                Some(Ok(Message::Binary(b))) => {
                    if let Some(id) = &device {
                        hub.phone_frame(id, &b);
                    }
                }
                Some(Ok(Message::Text(t))) => match serde_json::from_str::<FromPhone>(&t) {
                    Ok(FromPhone::Hello { v, device_id, name, token }) => {
                        if v != VERSION {
                            let _ = tx.send(Out::Msg(ToPhone::Error {
                                message: format!("Protocol v{v} is not supported; update both apps."),
                            }));
                            let _ = tx.send(Out::Close);
                            continue;
                        }
                        device = Some(device_id.clone());
                        hub.hello(conn, device_id, name, token, tx.clone());
                    }
                    Ok(FromPhone::Pair { code }) => hub.pair(conn, &code),
                    Ok(FromPhone::Pong { t, tp }) => {
                        if let Some(id) = &device {
                            hub.pong(id, t, tp);
                        }
                    }
                    Err(_) => {}
                },
                Some(Ok(Message::Close(_))) | Some(Err(_)) | None => break,
                Some(Ok(_)) => {}
            },
            _ = ping.tick() => {
                if device.is_some() && tx.send(Out::Msg(ToPhone::Ping { t: now_ms() })).is_err() {
                    break;
                }
            }
        }
        if writer.is_finished() {
            break;
        }
    }
    hub.disconnected(conn, device.as_deref());
    writer.abort();
}
