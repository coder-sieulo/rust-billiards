use std::{
    collections::HashMap,
    sync::{Arc, Weak},
    time::{Duration, Instant},
};

use axum::{
    extract::{
        State, WebSocketUpgrade,
        ws::{Message, WebSocket},
    },
    http::StatusCode,
    response::Response,
};
use serde::Deserialize;
use shared::{PHYSICS_HZ, Phase, PlayerProfile, RoomAction, RoomMessage, RoomState};
use tokio::sync::{Mutex, watch};

use crate::{AppState, table::Table};

const RECONNECT_WINDOW: Duration = Duration::from_secs(30);
const SEND_TIMEOUT: Duration = Duration::from_secs(5);

pub type Rooms = Arc<Mutex<HashMap<String, Arc<Mutex<Room>>>>>;

#[derive(Deserialize)]
struct Join {
    token: String,
    instance_id: String,
    room_code: String,
    #[serde(default)]
    create: bool,
    #[serde(default)]
    spectate: bool,
}

#[derive(Deserialize)]
struct DiscordUser {
    id: String,
    username: String,
    global_name: Option<String>,
    avatar: Option<String>,
}

#[derive(Deserialize)]
struct DiscordInstance {
    users: Vec<String>,
}

struct Seat {
    player: PlayerProfile,
    connection: u64,
    disconnected: Option<Instant>,
    last_request: u64,
    ready: bool,
}

pub struct Room {
    table: Table,
    seats: [Option<Seat>; 2],
    snapshots: watch::Sender<RoomState>,
    sequence: u64,
    next_connection: u64,
    connections: usize,
    wins: [u32; 2],
}

impl Room {
    fn new() -> Self {
        let table = Table::new();
        let state = RoomState {
            sequence: 0,
            contacts: 0,
            active: 0,
            groups: [None, None],
            breaking: true,
            phase: Phase::Waiting,
            winner: None,
            players: [None, None],
            balls: table.positions(),
            ball_motion: None,
            pocket_locations: [None; 16],
            pocketed_order: Vec::new(),
            wins: [0; 2],
            ready: [false; 2],
        };
        Self {
            table,
            seats: [None, None],
            snapshots: watch::channel(state).0,
            sequence: 0,
            next_connection: 0,
            connections: 0,
            wins: [0; 2],
        }
    }

    fn publish(&mut self) {
        self.sequence += 1;
        if self.snapshots.borrow().phase != Phase::GameOver
            && self.table.phase == Phase::GameOver
            && let Some(winner) = self.table.winner
        {
            self.wins[winner] = self.wins[winner].saturating_add(1);
        }
        self.snapshots.send_replace(RoomState {
            sequence: self.sequence,
            contacts: self.table.contacts,
            active: self.table.game.active,
            groups: self.table.game.groups,
            breaking: self.table.game.breaking,
            phase: self.table.phase,
            winner: self.table.winner,
            players: self
                .seats
                .each_ref()
                .map(|seat| seat.as_ref().map(|seat| seat.player.clone())),
            balls: self.table.positions(),
            ball_motion: (self.table.phase == Phase::Simulating).then(|| self.table.ball_motion()),
            pocket_locations: self.table.pocket_locations,
            pocketed_order: self.table.pocketed_order.clone(),
            wins: self.wins,
            ready: self
                .seats
                .each_ref()
                .map(|seat| seat.as_ref().is_some_and(|seat| seat.ready)),
        });
    }

    fn join(
        &mut self,
        player: PlayerProfile,
        spectate: bool,
    ) -> (u64, Option<usize>, watch::Receiver<RoomState>) {
        self.connections += 1;
        self.next_connection += 1;
        let connection = self.next_connection;
        if spectate {
            return (connection, None, self.snapshots.subscribe());
        }
        let seat = self
            .seats
            .iter()
            .position(|seat| {
                seat.as_ref()
                    .is_some_and(|seat| seat.player.id == player.id)
            })
            .or_else(|| self.seats.iter().position(Option::is_none));
        if let Some(index) = seat {
            self.seats[index] = Some(Seat {
                player,
                connection,
                disconnected: None,
                last_request: 0,
                ready: false,
            });
            self.publish();
        }
        (connection, seat, self.snapshots.subscribe())
    }

    fn disconnect(&mut self, connection: u64, seat: Option<usize>) {
        self.connections -= 1;
        if let Some(index) = seat
            && let Some(player) = &mut self.seats[index]
            && player.connection == connection
        {
            if self.table.phase == Phase::Waiting {
                self.seats[index] = None;
                self.publish();
            } else {
                player.disconnected = Some(Instant::now());
            }
        }
    }

    fn action(
        &mut self,
        connection: u64,
        seat: Option<usize>,
        action: RoomAction,
    ) -> Result<(), (u64, &'static str)> {
        if let RoomAction::Ready { ready } = action {
            if self.table.phase != Phase::Waiting {
                return Err((0, "Ván đã bắt đầu"));
            }
            let Some(player) = seat
                .and_then(|seat| self.seats[seat].as_mut())
                .filter(|player| player.connection == connection)
            else {
                return Err((0, "Chỉ người chơi có thể sẵn sàng"));
            };
            player.ready = ready;
            if self
                .seats
                .iter()
                .all(|seat| seat.as_ref().is_some_and(|player| player.ready))
            {
                self.table.phase = Phase::Aiming;
            }
            self.publish();
            return Ok(());
        }
        let request = match action {
            RoomAction::Ready { .. } => unreachable!(),
            RoomAction::Shoot { request, .. }
            | RoomAction::Place { request, .. }
            | RoomAction::Restart { request } => request,
        };
        let Some(index) = seat else {
            return Err((request, "Bạn đang xem ván"));
        };
        let Some(player) = &mut self.seats[index] else {
            return Err((request, "Ghế đã hết hạn"));
        };
        if player.connection != connection || request <= player.last_request {
            return Err((request, "Yêu cầu đã hết hạn"));
        }
        player.last_request = request;
        let accepted = match action {
            RoomAction::Restart { .. } if self.table.phase == Phase::GameOver => {
                for seat in &mut self.seats {
                    if seat
                        .as_ref()
                        .is_some_and(|seat| seat.disconnected.is_some())
                    {
                        *seat = None;
                        self.wins = [0; 2];
                    }
                }
                self.table = Table::new();
                for player in self.seats.iter_mut().flatten() {
                    player.ready = false;
                }
                true
            }
            RoomAction::Shoot { shot, .. } if index == self.table.game.active => {
                self.table.shoot(shot)
            }
            RoomAction::Place { position, .. } if index == self.table.game.active => {
                self.table.place(position)
            }
            _ => false,
        };
        if !accepted {
            return Err((request, "Thao tác không hợp lệ trong lượt này"));
        }
        self.publish();
        Ok(())
    }
}

pub async fn upgrade(
    State(state): State<AppState>,
    ws: WebSocketUpgrade,
) -> Result<Response, StatusCode> {
    if state
        .discord
        .as_ref()
        .and_then(|credentials| credentials.bot_token.as_ref())
        .is_none()
    {
        return Err(StatusCode::SERVICE_UNAVAILABLE);
    }
    Ok(ws
        .max_message_size(4096)
        .max_frame_size(4096)
        .on_upgrade(move |socket| serve(socket, state)))
}

async fn reject_join(socket: &mut WebSocket, reason: &str) -> bool {
    send(
        socket,
        RoomMessage::Rejected {
            request: 0,
            reason: reason.into(),
        },
    )
    .await
}

async fn serve(mut socket: WebSocket, state: AppState) {
    let Ok(Some(Ok(Message::Text(join)))) = tokio::time::timeout(SEND_TIMEOUT, socket.recv()).await
    else {
        return;
    };
    let Ok(join) = serde_json::from_str::<Join>(&join) else {
        return;
    };
    if join.room_code.len() != 8
        || !join
            .room_code
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
    {
        let _ = reject_join(&mut socket, "Mã phòng cần 8 ký tự A–Z hoặc 0–9").await;
        return;
    }
    let key = format!("{}:{}", join.instance_id, join.room_code);
    let create = join.create;
    let spectate = join.spectate;
    if create && spectate {
        let _ = reject_join(&mut socket, "Hãy nhập mã phòng có sẵn để quan sát.").await;
        return;
    }
    let Some(profile) = verify(&state, join).await else {
        let _ = send(
            &mut socket,
            RoomMessage::Rejected {
                request: 0,
                reason: "Discord chưa xác nhận bạn đang ở trong Activity".into(),
            },
        )
        .await;
        return;
    };
    let (room, connection, seat, mut snapshots) = {
        let mut rooms = state.rooms.lock().await;
        let exists = rooms.contains_key(&key);
        if exists == create {
            drop(rooms);
            let reason = if create {
                "Mã đã được dùng. Hãy tạo lại phòng."
            } else {
                "Không tìm thấy phòng trong phiên Activity này."
            };
            let _ = reject_join(&mut socket, reason).await;
            return;
        }
        let room = rooms
            .entry(key.clone())
            .or_insert_with(|| {
                let room = Arc::new(Mutex::new(Room::new()));
                tokio::spawn(tick_room(
                    Arc::downgrade(&room),
                    Arc::downgrade(&state.rooms),
                    key,
                ));
                room
            })
            .clone();
        let (connection, seat, snapshots) = room.lock().await.join(profile, spectate);
        (room, connection, seat, snapshots)
    };
    if send(&mut socket, RoomMessage::Joined { seat }).await {
        let initial = snapshots.borrow_and_update().clone();
        if send(
            &mut socket,
            RoomMessage::Snapshot {
                state: Box::new(initial),
            },
        )
        .await
        {
            let mut heartbeat = tokio::time::interval(Duration::from_secs(15));
            let mut last_seen = Instant::now();
            loop {
                tokio::select! {
                    _ = heartbeat.tick() => {
                        if last_seen.elapsed() > Duration::from_secs(40)
                            || !matches!(tokio::time::timeout(SEND_TIMEOUT, socket.send(Message::Ping(Default::default()))).await, Ok(Ok(()))) {
                            break;
                        }
                    }
                    Ok(()) = snapshots.changed() => {
                        let state = snapshots.borrow_and_update().clone();
                        if !send(&mut socket, RoomMessage::Snapshot { state: Box::new(state) }).await {
                            break;
                        }
                    }
                    incoming = socket.recv() => {
                        last_seen = Instant::now();
                        match incoming {
                            Some(Ok(Message::Text(text))) => {
                                if let Ok(action) = serde_json::from_str(&text) {
                                    let result = room.lock().await.action(connection, seat, action);
                                    if let Err((request, reason)) = result
                                        && !send(&mut socket, RoomMessage::Rejected { request, reason: reason.into() }).await
                                    {
                                        break;
                                    }
                                }
                            }
                            Some(Ok(Message::Ping(_) | Message::Pong(_))) => {}
                            _ => break,
                        }
                    }
                }
            }
        }
    }
    room.lock().await.disconnect(connection, seat);
}

async fn send(socket: &mut WebSocket, message: RoomMessage) -> bool {
    let Ok(json) = serde_json::to_string(&message) else {
        return false;
    };
    matches!(
        tokio::time::timeout(SEND_TIMEOUT, socket.send(Message::Text(json.into()))).await,
        Ok(Ok(()))
    )
}

async fn verify(state: &AppState, join: Join) -> Option<PlayerProfile> {
    let discord = state.discord.as_ref()?;
    if join.token.is_empty()
        || join.instance_id.is_empty()
        || join.instance_id.len() > 128
        || !join
            .instance_id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
    {
        return None;
    }
    let user = state
        .http
        .get("https://discord.com/api/v10/users/@me")
        .bearer_auth(join.token);
    let instance = state
        .http
        .get(format!(
            "https://discord.com/api/v10/applications/{}/activity-instances/{}",
            discord.client_id, join.instance_id
        ))
        .header(
            "Authorization",
            format!("Bot {}", discord.bot_token.as_ref()?),
        );
    let (user, instance) = tokio::try_join!(user.send(), instance.send()).ok()?;
    let user: DiscordUser = user.error_for_status().ok()?.json().await.ok()?;
    let instance: DiscordInstance = instance.error_for_status().ok()?.json().await.ok()?;
    if !instance.users.contains(&user.id) {
        return None;
    }
    let avatar_url = user
        .avatar
        .map(|avatar| format!("/discord-cdn/avatars/{}/{avatar}.png?size=64", user.id));
    Some(PlayerProfile {
        id: user.id,
        name: user.global_name.unwrap_or(user.username),
        avatar_url,
        instance_id: join.instance_id,
    })
}

async fn tick_room(
    room: Weak<Mutex<Room>>,
    rooms: Weak<Mutex<HashMap<String, Arc<Mutex<Room>>>>>,
    instance: String,
) {
    let mut timer = tokio::time::interval(Duration::from_secs_f64(1.0 / f64::from(PHYSICS_HZ)));
    timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut tick = 0_u32;
    loop {
        timer.tick().await;
        let (Some(room), Some(rooms)) = (room.upgrade(), rooms.upgrade()) else {
            return;
        };
        tick = tick.wrapping_add(1);
        if tick.is_multiple_of(PHYSICS_HZ) {
            let mut rooms = rooms.lock().await;
            let mut room = room.lock().await;
            let expired = room.seats.each_ref().map(|seat| {
                seat.as_ref()
                    .and_then(|seat| seat.disconnected)
                    .is_some_and(|at| at.elapsed() >= RECONNECT_WINDOW)
            });
            if room.connections == 0
                && room
                    .seats
                    .iter()
                    .enumerate()
                    .all(|(index, seat)| seat.is_none() || expired[index])
            {
                rooms.remove(&instance);
                return;
            }
            if expired.into_iter().any(|value| value) && room.table.phase != Phase::GameOver {
                room.table.phase = Phase::GameOver;
                room.table.winner = match expired {
                    [true, false] => Some(1),
                    [false, true] => Some(0),
                    _ => None,
                };
                room.publish();
            }
        }
        let mut room = room.lock().await;
        if room.table.phase == Phase::Simulating {
            room.table.step();
            if tick.is_multiple_of(4) || room.table.phase != Phase::Simulating {
                room.publish();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::Shot;

    fn profile(id: &str) -> PlayerProfile {
        PlayerProfile {
            id: id.into(),
            name: id.into(),
            avatar_url: None,
            instance_id: "test-room".into(),
        }
    }

    #[test]
    fn score_records_a_finished_rack_once() {
        let mut room = Room::new();
        let (connection, seat, _) = room.join(profile("first"), false);
        room.join(profile("second"), false);
        room.table.phase = Phase::GameOver;
        room.table.winner = Some(0);
        room.publish();
        room.publish();
        assert_eq!(room.snapshots.borrow().wins, [1, 0]);
        assert!(
            room.action(connection, seat, RoomAction::Restart { request: 1 })
                .is_ok()
        );
        let state = room.snapshots.borrow();
        assert_eq!(state.wins, [1, 0]);
        assert!(state.pocketed_order.is_empty());
    }

    #[test]
    fn explicit_spectator_preserves_open_seat_and_existing_player() {
        let mut room = Room::new();
        let (host, _, _) = room.join(profile("host"), false);
        let (viewer, seat, snapshots) = room.join(profile("host"), true);
        assert_eq!(seat, None);
        assert!(snapshots.borrow().players[1].is_none());
        assert_eq!(room.seats[0].as_ref().unwrap().connection, host);
        assert!(
            room.action(viewer, seat, RoomAction::Ready { ready: true })
                .is_err()
        );
        assert_eq!(room.join(profile("guest"), false).1, Some(1));
        room.disconnect(viewer, seat);
    }

    #[test]
    fn only_active_seat_can_shoot_and_rejoin_replaces_old_connection() {
        let mut room = Room::new();
        let (first, seat_zero, _) = room.join(profile("first"), false);
        let (second, seat_one, _) = room.join(profile("second"), false);
        let (third, spectator, _) = room.join(profile("third"), false);
        assert_eq!((seat_zero, seat_one, spectator), (Some(0), Some(1), None));
        assert_eq!(room.table.phase, Phase::Waiting);
        assert!(
            room.action(first, seat_zero, RoomAction::Ready { ready: true })
                .is_ok()
        );
        assert_eq!(room.table.phase, Phase::Waiting);
        assert!(
            room.action(third, spectator, RoomAction::Ready { ready: true })
                .is_err()
        );
        assert!(
            room.action(second, seat_one, RoomAction::Ready { ready: true })
                .is_ok()
        );
        assert_eq!(room.table.phase, Phase::Aiming);
        let shoot = || RoomAction::Shoot {
            request: 1,
            shot: Shot {
                angle: 0.0,
                power: 1.0,
                tip: Default::default(),
            },
        };
        assert!(room.action(second, seat_one, shoot()).is_err());
        assert!(room.action(third, spectator, shoot()).is_err());
        room.disconnect(first, seat_zero);
        let (reconnected, seat, snapshot) = room.join(profile("first"), false);
        assert_eq!(seat, seat_zero);
        assert_eq!(snapshot.borrow().phase, Phase::Aiming);
        assert!(room.action(first, seat_zero, shoot()).is_err());
        assert!(room.action(reconnected, seat, shoot()).is_ok());
        assert!(room.action(reconnected, seat, shoot()).is_err());
        assert_eq!(snapshot.borrow().phase, Phase::Simulating);
    }
}
