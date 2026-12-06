use serde_json::{json, Value};
use std::io::{Read, Write};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use uuid::Uuid;

#[derive(Debug, Clone)]
enum PresenceState {
    Idle {
        started_at: u64,
    },
    Playing {
        title: String,
        state_label: String,
        cover_url: Option<String>,
        started_at: u64,
    },
    Cleared,
}

enum RpcCommand {
    SetIdle,
    SetPlaying {
        title: String,
        state_label: String,
        cover_url: Option<String>,
    },
    Clear,
}

#[derive(Clone)]
pub struct DiscordRpcHandle {
    tx: Sender<RpcCommand>,
}

impl DiscordRpcHandle {
    pub fn start(client_id: &'static str) -> Self {
        let (tx, rx) = mpsc::channel::<RpcCommand>();
        std::thread::Builder::new()
            .name("hextapp-discord-rpc".to_string())
            .spawn(move || run_rpc_loop(client_id, rx))
            .ok();
        Self { tx }
    }

    pub fn set_idle(&self) {
        let _ = self.tx.send(RpcCommand::SetIdle);
    }

    pub fn set_playing(&self, title: &str, state_label: &str, cover_url: Option<&str>) {
        let _ = self.tx.send(RpcCommand::SetPlaying {
            title: title.to_string(),
            state_label: state_label.to_string(),
            cover_url: cover_url.map(|s| s.to_string()),
        });
    }

    #[allow(dead_code)]
    pub fn clear(&self) {
        let _ = self.tx.send(RpcCommand::Clear);
    }
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn clamp_discord_str(s: &str, fallback: &str) -> String {
    let trimmed = s.trim();
    if trimmed.len() < 2 {
        return fallback.to_string();
    }
    trimmed.chars().take(128).collect()
}

fn build_activity_payload(presence: &PresenceState) -> Value {
    let pid = std::process::id();
    let nonce = Uuid::new_v4().to_string();
    let activity = match presence {
        PresenceState::Cleared => Value::Null,
        PresenceState::Idle { started_at } => json!({
            "details": "Explorando la biblioteca",
            "state": "Hextapp Launcher",
            "timestamps": { "start": started_at },
            "assets": {
                "large_image": "hextapp_logo",
                "large_text": "Hextapp Launcher"
            },
            "buttons": [
                { "label": "Descargar Hextapp", "url": "https://www.hextapp.com" }
            ]
        }),
        PresenceState::Playing {
            title,
            state_label,
            cover_url,
            started_at,
        } => {
            let details = clamp_discord_str(title, "Jugando en Hextapp");
            let state = clamp_discord_str(state_label, "Hextapp Sandbox");
            let large_image = cover_url
                .as_deref()
                .filter(|u| {
                    (u.starts_with("https://") || u.starts_with("http://")) && u.len() <= 256
                })
                .unwrap_or("hextapp_logo");
            json!({
                "details": details,
                "state": state,
                "timestamps": { "start": started_at },
                "assets": {
                    "large_image": large_image,
                    "large_text": details,
                    "small_image": "hextapp_logo",
                    "small_text": "Hextapp Launcher"
                },
                "buttons": [
                    { "label": "Descargar Hextapp", "url": "https://www.hextapp.com" }
                ]
            })
        }
    };

    json!({
        "cmd": "SET_ACTIVITY",
        "args": {
            "pid": pid,
            "activity": activity
        },
        "nonce": nonce
    })
}

#[cfg(target_os = "windows")]
struct IpcSocket {
    pipe: std::fs::File,
}

#[cfg(target_os = "windows")]
impl IpcSocket {
    fn connect(client_id: &str) -> Option<Self> {
        for i in 0..10 {
            let path = format!(r"\\.\pipe\discord-ipc-{i}");
            let Ok(pipe) = std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open(&path)
            else {
                continue;
            };
            let mut sock = Self { pipe };
            let handshake = json!({ "v": 1, "client_id": client_id });
            if sock.send_frame(0, &handshake).is_ok() && sock.read_frame().is_ok() {
                return Some(sock);
            }
        }
        None
    }

    fn send_frame(&mut self, opcode: u32, payload: &Value) -> std::io::Result<()> {
        let body = serde_json::to_vec(payload)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        let mut header = [0u8; 8];
        header[0..4].copy_from_slice(&opcode.to_le_bytes());
        header[4..8].copy_from_slice(&(body.len() as u32).to_le_bytes());
        self.pipe.write_all(&header)?;
        self.pipe.write_all(&body)?;
        self.pipe.flush()
    }

    fn read_frame(&mut self) -> std::io::Result<(u32, Vec<u8>)> {
        let mut header = [0u8; 8];
        self.pipe.read_exact(&mut header)?;
        let opcode = u32::from_le_bytes([header[0], header[1], header[2], header[3]]);
        let len = u32::from_le_bytes([header[4], header[5], header[6], header[7]]) as usize;
        if len > 1024 * 1024 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "Discord IPC frame too large",
            ));
        }
        let mut buf = vec![0u8; len];
        self.pipe.read_exact(&mut buf)?;
        Ok((opcode, buf))
    }

    fn set_presence(&mut self, presence: &PresenceState) -> std::io::Result<()> {
        let payload = build_activity_payload(presence);
        self.send_frame(1, &payload)?;
        let _ = self.read_frame();
        Ok(())
    }
}

#[cfg(not(target_os = "windows"))]
struct IpcSocket;

#[cfg(not(target_os = "windows"))]
impl IpcSocket {
    fn connect(_client_id: &str) -> Option<Self> {
        None
    }
    fn set_presence(&mut self, _presence: &PresenceState) -> std::io::Result<()> {
        Ok(())
    }
}

fn run_rpc_loop(client_id: &str, rx: mpsc::Receiver<RpcCommand>) {
    let mut current = PresenceState::Idle {
        started_at: unix_now(),
    };
    let mut socket = IpcSocket::connect(client_id);
    if let Some(ref mut s) = socket {
        if s.set_presence(&current).is_err() {
            socket = None;
        }
    }

    loop {
        match rx.recv_timeout(Duration::from_secs(10)) {
            Ok(cmd) => {
                match cmd {
                    RpcCommand::SetIdle => {
                        current = PresenceState::Idle {
                            started_at: unix_now(),
                        };
                    }
                    RpcCommand::SetPlaying {
                        title,
                        state_label,
                        cover_url,
                    } => {
                        current = PresenceState::Playing {
                            title,
                            state_label,
                            cover_url,
                            started_at: unix_now(),
                        };
                    }
                    RpcCommand::Clear => {
                        current = PresenceState::Cleared;
                    }
                }
                if socket.is_none() {
                    socket = IpcSocket::connect(client_id);
                }
                if let Some(ref mut s) = socket {
                    if s.set_presence(&current).is_err() {
                        socket = None;
                        if let Some(mut fresh) = IpcSocket::connect(client_id) {
                            let _ = fresh.set_presence(&current);
                            socket = Some(fresh);
                        }
                    }
                }
            }
            Err(RecvTimeoutError::Timeout) => {
                // Reconnect automatically if Discord was opened after Hextapp Launcher.
                if socket.is_none() {
                    if let Some(mut fresh) = IpcSocket::connect(client_id) {
                        if fresh.set_presence(&current).is_ok() {
                            socket = Some(fresh);
                        }
                    }
                }
            }
            Err(RecvTimeoutError::Disconnected) => {
                if let Some(ref mut s) = socket {
                    let _ = s.set_presence(&PresenceState::Cleared);
                }
                break;
            }
        }
    }
}
