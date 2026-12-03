mod password;

#[cfg(test)]
mod tests;

use std::{
    collections::{HashMap, HashSet},
    net::{Ipv4Addr, SocketAddr},
    path::Path,
    time::{Duration, Instant},
};

use anyhow::{Context, Result};
use ara::proto::{PeerInfo, RoomInfo};
use ara::{OFFLINE_AFTER_SECS, VIRTUAL_PREFIX, VIRTUAL_SUBNET};
pub(crate) use password::random_hex;
use password::Password;

pub const ROOM_LIMIT: u8 = 8;

#[derive(Default)]
pub struct State {
    rooms: HashMap<String, Room>,
    tokens: HashMap<String, TokenInfo>,
    banned: HashSet<String>,
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
struct TokenInfo {
    #[serde(default)]
    created: String,
    #[serde(default)]
    revoked: bool,
}

struct Room {
    password: Password,
    creator_id: String,
    creator_name: String,
    peers: HashMap<String, Peer>,
    allocated: HashMap<String, Ipv4Addr>,
    next_host: u16,
}

struct Peer {
    virtual_ip: Ipv4Addr,
    candidates: Vec<SocketAddr>,
    tcp: Vec<SocketAddr>,
    symmetric: bool,
    nickname: String,
    last_seen: Instant,
}

fn random_code() -> String {
    use rand::Rng;
    const CH: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    let mut r = rand::thread_rng();
    (0..6)
        .map(|_| CH[r.gen_range(0..CH.len())] as char)
        .collect()
}

impl State {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn load_tokens(&mut self, path: &Path) {
        if let Ok(text) = std::fs::read_to_string(path) {
            if let Ok(tokens) = serde_json::from_str::<HashMap<String, TokenInfo>>(&text) {
                self.tokens = tokens;
            }
        }
    }

    pub fn save_tokens(&self, path: &Path) -> Result<()> {
        let json = serde_json::to_string_pretty(&self.tokens)?;
        std::fs::write(path, json).with_context(|| format!("write {}", path.display()))
    }

    pub fn gen_token(&mut self) -> String {
        let token = random_hex(24);
        self.tokens.insert(
            token.clone(),
            TokenInfo {
                created: format!("{:?}", Instant::now()),
                revoked: false,
            },
        );
        token
    }

    pub fn verify_token(&self, token: &str) -> bool {
        self.tokens.is_empty() || self.tokens.get(token).is_some_and(|t| !t.revoked)
    }

    /// Access tokens configured -> the server requires a DH challenge.
    pub fn access_enabled(&self) -> bool {
        !self.tokens.is_empty()
    }

    pub fn is_banned(&self, public_key: &str) -> bool {
        self.banned.contains(public_key)
    }

    /// Create a room with a generated short code; returns the code.
    pub fn create_room(
        &mut self,
        password: &str,
        creator_id: &str,
        creator_name: &str,
    ) -> Result<String, String> {
        if self.is_banned(creator_id) {
            return Err("id banned by server".into());
        }
        let mut code = random_code();
        while self.rooms.contains_key(&code) {
            code = random_code();
        }
        self.rooms.insert(
            code.clone(),
            Room {
                password: Password::new(password),
                creator_id: creator_id.to_string(),
                creator_name: creator_name.to_string(),
                peers: HashMap::new(),
                allocated: HashMap::new(),
                next_host: 1,
            },
        );
        Ok(code)
    }

    /// Join (or implicitly create, legacy behaviour) a room. Returns the VIP.
    #[allow(clippy::too_many_arguments)]
    pub fn join_room(
        &mut self,
        code: &str,
        password: &str,
        public_key: &str,
        nickname: &str,
        candidates: Vec<SocketAddr>,
        tcp: Vec<SocketAddr>,
        symmetric: bool,
    ) -> Result<Ipv4Addr, String> {
        if self.banned.contains(public_key) {
            return Err("id banned by server".into());
        }
        let room = self.rooms.entry(code.to_string()).or_insert_with(|| Room {
            password: Password::new(password),
            creator_id: public_key.to_string(),
            creator_name: nickname.to_string(),
            peers: HashMap::new(),
            allocated: HashMap::new(),
            next_host: 1,
        });
        if !room.password.verify(password) {
            return Err("wrong room password".into());
        }
        if !room.peers.contains_key(public_key) && room.peers.len() >= ROOM_LIMIT as usize {
            return Err(format!("room full ({ROOM_LIMIT} peers)"));
        }
        let vip = match room.allocated.get(public_key) {
            Some(vip) => *vip,
            None => {
                if room.next_host > 254 {
                    return Err("room address space exhausted".into());
                }
                let mut o = VIRTUAL_SUBNET.octets();
                o[3] = room.next_host as u8;
                room.next_host += 1;
                let vip = Ipv4Addr::from(o);
                room.allocated.insert(public_key.to_string(), vip);
                vip
            }
        };
        room.peers.insert(
            public_key.to_string(),
            Peer {
                virtual_ip: vip,
                candidates,
                tcp,
                symmetric,
                nickname: nickname.to_string(),
                last_seen: Instant::now(),
            },
        );
        Ok(vip)
    }

    /// Legacy M1/M2 registration: network name acts as the room code and the
    /// shared secret as its password.
    pub fn register(
        &mut self,
        network: &str,
        secret: &str,
        public_key: &str,
        candidates: Vec<SocketAddr>,
        tcp: Vec<SocketAddr>,
        symmetric: bool,
    ) -> Result<Ipv4Addr, String> {
        self.join_room(network, secret, public_key, "", candidates, tcp, symmetric)
    }

    /// Join a room that already exists. Unknown codes are rejected instead of
    /// silently creating a room with the caller's chosen password.
    #[allow(clippy::too_many_arguments)]
    pub fn join_existing_room(
        &mut self,
        code: &str,
        password: &str,
        public_key: &str,
        nickname: &str,
        candidates: Vec<SocketAddr>,
        tcp: Vec<SocketAddr>,
        symmetric: bool,
    ) -> Result<Ipv4Addr, String> {
        if !self.rooms.contains_key(code) {
            return Err("room does not exist".into());
        }
        self.join_room(
            code, password, public_key, nickname, candidates, tcp, symmetric,
        )
    }

    pub fn room_list(&self) -> Vec<RoomInfo> {
        let mut out: Vec<RoomInfo> = self
            .rooms
            .iter()
            .filter(|(_, room)| !room.peers.is_empty())
            .map(|(code, r)| RoomInfo {
                code: code.clone(),
                creator: r.creator_name.clone(),
                creator_id: r.creator_id.clone(),
                members: r.peers.len().min(u8::MAX as usize) as u8,
                limit: ROOM_LIMIT,
            })
            .collect();
        out.sort_by(|a, b| a.code.cmp(&b.code));
        out
    }

    pub fn room_of(&self, public_key: &str) -> Option<String> {
        self.rooms
            .iter()
            .find(|(_, r)| r.peers.contains_key(public_key))
            .map(|(code, _)| code.clone())
    }

    pub fn kick_room(&mut self, code: &str) -> Vec<String> {
        self.rooms
            .remove(code)
            .map(|r| r.peers.into_keys().collect())
            .unwrap_or_default()
    }

    pub fn kick_peer(&mut self, public_key: &str) -> Vec<String> {
        self.banned.insert(public_key.to_string());
        let mut hit = Vec::new();
        self.rooms.retain(|code, room| {
            if room.peers.remove(public_key).is_some() {
                hit.push(code.clone());
            }
            !room.peers.is_empty()
        });
        hit
    }

    pub fn update_candidates(
        &mut self,
        code: &str,
        public_key: &str,
        candidates: Vec<SocketAddr>,
        tcp: Vec<SocketAddr>,
        symmetric: bool,
    ) {
        if let Some(room) = self.rooms.get_mut(code) {
            if let Some(p) = room.peers.get_mut(public_key) {
                p.candidates = candidates;
                p.tcp = tcp;
                p.symmetric = symmetric;
                p.last_seen = Instant::now();
            }
        }
    }

    pub fn heartbeat(&mut self, code: &str, public_key: &str) {
        if let Some(room) = self.rooms.get_mut(code) {
            if let Some(p) = room.peers.get_mut(public_key) {
                p.last_seen = Instant::now();
            }
        }
    }

    pub fn remove(&mut self, code: &str, public_key: &str) {
        if self.rooms.get_mut(code).is_some_and(|room| {
            room.peers.remove(public_key);
            room.peers.is_empty()
        }) {
            self.rooms.remove(code);
        }
    }

    /// Remove idle peers and any rooms left empty. Returns affected room codes.
    pub fn sweep(&mut self) -> Vec<String> {
        let cutoff = Duration::from_secs(OFFLINE_AFTER_SECS);
        let mut changed = Vec::new();
        self.rooms.retain(|code, room| {
            let before = room.peers.len();
            room.peers
                .retain(|_, peer| peer.last_seen.elapsed() < cutoff);
            if room.peers.len() != before || room.peers.is_empty() {
                changed.push(code.clone());
            }
            !room.peers.is_empty()
        });
        changed
    }

    pub(crate) fn has_peer(&self, code: &str, key: &str) -> bool {
        self.rooms
            .get(code)
            .is_some_and(|room| room.peers.contains_key(key))
    }

    pub fn peers(&self, code: &str) -> Vec<PeerInfo> {
        let mut out: Vec<PeerInfo> = self
            .rooms
            .get(code)
            .map(|room| {
                room.peers
                    .iter()
                    .map(|(k, p)| PeerInfo {
                        public_key: k.clone(),
                        virtual_ip: p.virtual_ip,
                        candidates: p.candidates.clone(),
                        tcp: p.tcp.clone(),
                        symmetric: p.symmetric,
                        nickname: p.nickname.clone(),
                    })
                    .collect()
            })
            .unwrap_or_default();
        out.sort_by_key(|p| p.virtual_ip);
        out
    }

    pub fn prefix(&self) -> u8 {
        VIRTUAL_PREFIX
    }

    pub fn allocations(&self) -> Vec<Alloc> {
        let mut out = Vec::new();
        for (code, room) in &self.rooms {
            for (key, vip) in &room.allocated {
                out.push(Alloc {
                    network: code.clone(),
                    password_salt: room.password.salt.clone(),
                    password_hash: room.password.hash.clone(),
                    creator_id: room.creator_id.clone(),
                    creator_name: room.creator_name.clone(),
                    public_key: key.clone(),
                    virtual_ip: *vip,
                });
            }
        }
        out
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Alloc {
    pub network: String,
    #[serde(default)]
    pub password_salt: String,
    #[serde(default)]
    pub password_hash: String,
    #[serde(default)]
    pub creator_id: String,
    #[serde(default)]
    pub creator_name: String,
    pub public_key: String,
    pub virtual_ip: Ipv4Addr,
}
