use super::*;

use super::password::hash_password;
fn cands() -> Vec<SocketAddr> {
    vec!["1.2.3.4:5".parse().unwrap()]
}

#[test]
fn sequential_allocation_and_reclaim() {
    let mut s = State::new();
    let a = s
        .register("n", "sec", "keyA", cands(), vec![], false)
        .unwrap();
    let b = s
        .register("n", "sec", "keyB", cands(), vec![], false)
        .unwrap();
    assert_eq!(a, Ipv4Addr::new(10, 99, 0, 1));
    assert_eq!(b, Ipv4Addr::new(10, 99, 0, 2));
    let a2 = s
        .register("n", "sec", "keyA", cands(), vec![], false)
        .unwrap();
    assert_eq!(a, a2);
    assert_eq!(s.peers("n").len(), 2);
}

#[test]
fn wrong_password_rejected() {
    let mut s = State::new();
    let code = s.create_room("pw", "keyA", "alice").unwrap();
    assert!(s
        .join_room(&code, "wrong", "keyB", "", cands(), vec![], false)
        .is_err());
    assert!(s
        .join_room(&code, "pw", "keyB", "", cands(), vec![], false)
        .is_ok());
}

#[test]
fn room_limit_is_eight() {
    let mut s = State::new();
    let code = s.create_room("pw", "creator", "alice").unwrap();
    for i in 0..ROOM_LIMIT {
        s.join_room(&code, "pw", &format!("k{i}"), "", cands(), vec![], false)
            .unwrap();
    }
    assert!(s
        .join_room(&code, "pw", "k8", "", cands(), vec![], false)
        .is_err());
}

#[test]
fn rooms_are_isolated() {
    let mut s = State::new();
    let a = s.create_room("pw", "ka", "alice").unwrap();
    let b = s.create_room("pw", "kb", "bob").unwrap();
    s.join_room(&a, "pw", "ka", "", cands(), vec![], false)
        .unwrap();
    s.join_room(&b, "pw", "kb", "", cands(), vec![], false)
        .unwrap();
    assert_eq!(s.peers(&a).len(), 1);
    assert_eq!(s.peers(&b).len(), 1);
    assert_eq!(s.room_list().len(), 2);
}

#[test]
fn kick_room_and_peer() {
    let mut s = State::new();
    let code = s.create_room("pw", "ka", "alice").unwrap();
    s.join_room(&code, "pw", "ka", "", cands(), vec![], false)
        .unwrap();
    s.join_room(&code, "pw", "kb", "", cands(), vec![], false)
        .unwrap();
    let hit = s.kick_room(&code);
    assert_eq!(hit.len(), 2);
    assert!(s.peers(&code).is_empty());

    let code2 = s.create_room("pw", "ka", "alice").unwrap();
    s.join_room(&code2, "pw", "ka", "", cands(), vec![], false)
        .unwrap();
    assert!(s.kick_peer("ka").contains(&code2));
    assert!(s.is_banned("ka"));
    assert!(s
        .join_room(&code2, "pw", "ka", "", cands(), vec![], false)
        .is_err());
}

#[test]
fn access_tokens_gate_registration() {
    let mut s = State::new();
    assert!(!s.access_enabled());
    assert!(s.verify_token("anything")); // no tokens configured -> legacy open
    let token = s.gen_token();
    assert!(s.access_enabled());
    assert!(s.verify_token(&token));
    assert!(!s.verify_token("bogus"));
    s.tokens.get_mut(&token).unwrap().revoked = true;
    assert!(!s.verify_token(&token));
}

#[test]
fn merge_from_restore_keeps_password() {
    let mut s = State::new();
    s.restore(
        "AB12CD",
        "salt",
        &hash_password("pw", "salt"),
        "ka",
        "alice",
        "ka",
        Ipv4Addr::new(10, 99, 0, 1),
    );
    assert!(s
        .join_room("AB12CD", "pw", "kb", "", cands(), vec![], false)
        .is_ok());
    assert!(s
        .join_room("AB12CD", "bad", "kc", "", cands(), vec![], false)
        .is_err());
}

#[test]
fn nickname_roundtrips() {
    let mut s = State::new();
    let code = s.create_room("pw", "ka", "alice").unwrap();
    s.join_room(&code, "pw", "ka", "Alice", cands(), vec![], false)
        .unwrap();
    assert_eq!(s.peers(&code)[0].nickname, "Alice");
}

#[test]
fn empty_rooms_hide_rejoin_and_expire() {
    let mut state = State::new();
    let code = state.create_room("", "ka", "alice").unwrap();
    assert!(state.room_list().is_empty());
    let addr = state
        .join_existing_room(&code, "", "ka", "", cands(), vec![], false)
        .unwrap();
    state.remove(&code, "ka");
    assert!(state.room_list().is_empty());
    let deadline = state.rooms[&code].expires_at.unwrap();

    let mut restarted = State::new();
    restarted.restore_allocations(state.allocations());
    assert_eq!(restarted.rooms[&code].expires_at, Some(deadline));
    assert!(restarted.room_list().is_empty());
    assert_eq!(
        restarted
            .join_existing_room(&code, "", "ka", "", cands(), vec![], false)
            .unwrap(),
        addr,
    );

    assert!(state.sweep_at(deadline - Duration::from_secs(1)).is_empty());
    assert_eq!(state.sweep_at(deadline), vec![code.clone()]);
    assert!(state.allocations().is_empty());
    assert!(state
        .join_existing_room(&code, "", "ka", "", cands(), vec![], false)
        .is_err());
}

#[test]
fn heartbeat_sweep_starts_grace_only_after_last_peer() {
    let mut state = State::new();
    for key in ["ka", "kb"] {
        state
            .register("room", "", key, vec![], vec![], false)
            .unwrap();
    }
    let stale = Instant::now() - Duration::from_secs(OFFLINE_AFTER_SECS);
    state
        .rooms
        .get_mut("room")
        .unwrap()
        .peers
        .get_mut("ka")
        .unwrap()
        .last_seen = stale;
    let now = SystemTime::now();
    assert_eq!(state.sweep_at(now), vec!["room"]);
    assert_eq!(state.room_list()[0].members, 1);
    let room = state.rooms.get_mut("room").unwrap();
    assert_eq!(room.expires_at, None);
    room.peers.get_mut("kb").unwrap().last_seen = stale;
    assert_eq!(state.sweep_at(now), vec!["room"]);
    assert!(state.room_list().is_empty());
    assert_eq!(state.rooms["room"].expires_at, Some(now + EMPTY_ROOM_GRACE));
}

#[test]
fn old_snapshots_get_one_reconnect_window_and_expired_snapshots_stay_expired() {
    let legacy = r#"[{"network":"ABC234","public_key":"ka","virtual_ip":"10.99.0.1"}]"#;
    let mut state = State::new();
    state.restore_allocations(serde_json::from_str(legacy).unwrap());
    assert!(state.room_list().is_empty());
    let mut saved = state.allocations();
    assert!(saved[0].expires_at.unwrap() > SystemTime::now());
    saved[0].expires_at = Some(SystemTime::now() - Duration::from_secs(1));
    let mut restarted = State::new();
    restarted.restore_allocations(saved);
    assert!(restarted.allocations().is_empty());
}
