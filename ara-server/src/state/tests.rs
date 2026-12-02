use super::*;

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
    assert!(!s.rooms.contains_key(&code2));
    assert!(s
        .join_existing_room(&code2, "pw", "kb", "", cands(), vec![], false)
        .is_err());
    assert!(s.create_room("pw", "ka", "alice").is_err());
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
fn nickname_roundtrips() {
    let mut s = State::new();
    let code = s.create_room("pw", "ka", "alice").unwrap();
    s.join_room(&code, "pw", "ka", "Alice", cands(), vec![], false)
        .unwrap();
    assert_eq!(s.peers(&code)[0].nickname, "Alice");
}

#[test]
fn last_departure_removes_room_and_allocations() {
    let mut state = State::new();
    let code = state.create_room("", "ka", "alice").unwrap();
    for key in ["ka", "kb"] {
        state
            .join_existing_room(&code, "", key, "", cands(), vec![], false)
            .unwrap();
    }
    state.remove(&code, "ka");
    assert_eq!(state.room_list()[0].members, 1);
    assert_eq!(state.allocations().len(), 2);
    state.remove(&code, "kb");
    assert!(state.room_list().is_empty());
    assert!(state.allocations().is_empty());
    assert_eq!(
        state.join_existing_room(&code, "", "ka", "", cands(), vec![], false),
        Err("room does not exist".into()),
    );
}

#[test]
fn heartbeat_sweep_removes_room_only_after_last_peer() {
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
    assert_eq!(state.sweep(), vec!["room"]);
    assert_eq!(state.room_list()[0].members, 1);
    let room = state.rooms.get_mut("room").unwrap();
    room.peers.get_mut("kb").unwrap().last_seen = stale;
    assert_eq!(state.sweep(), vec!["room"]);
    assert!(state.room_list().is_empty());
    assert!(!state.rooms.contains_key("room"));
}
