use super::*;

fn created_cfg() -> ResolvedConfig {
    ResolvedConfig {
        network: String::new(),
        secret: String::new(),
        server_host: "127.0.0.1".into(),
        server_port: 23947,
        local_port: 0,
        tcp_port: 0,
        identity_path: None,
        room_code: String::new(),
        room_password: "pw".into(),
        access_token: String::new(),
        server_pub: String::new(),
        server_cert_pem: String::new(),
        nickname: String::new(),
        create_room: true,
        direct_peer_addr: None,
        direct_peer_key: String::new(),
        direct_peer_vip: None,
        direct_vip: None,
    }
}

#[test]
fn reconnect_rejoins_created_room() {
    let mut cfg = created_cfg();
    let snapshot = RoomSnapshot {
        room_code: "ABC123".into(),
        ..Default::default()
    };
    let (tx, _rx) = oneshot::channel::<Ipv4Addr>();
    reuse_created_room(&mut cfg, &Some(tx), &snapshot);
    assert!(cfg.create_room);

    let (tx, _rx) = oneshot::channel::<Ipv4Addr>();
    drop(tx);
    let assigned: Option<oneshot::Sender<Ipv4Addr>> = None;
    reuse_created_room(&mut cfg, &assigned, &snapshot);
    assert!(!cfg.create_room);
    assert_eq!(cfg.room_code, "ABC123");

    let mut join = created_cfg();
    join.create_room = false;
    join.room_code = "JOINME".into();
    reuse_created_room(&mut join, &assigned, &snapshot);
    assert_eq!(join.room_code, "JOINME");
}

#[test]
fn own_public_key_is_stable() {
    let dir = std::env::temp_dir().join(format!("ara-id-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("identity.key");
    let a = own_public_key(Some(&path));
    let b = own_public_key(Some(&path));
    assert_eq!(a, b);
    assert!(!a.is_empty());
    std::fs::remove_dir_all(&dir).ok();
}
