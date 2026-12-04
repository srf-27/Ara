use std::time::Duration;

use super::*;

#[test]
fn independent_session_capabilities_and_stale_events() {
    let mut app = AraApp::empty();
    app.phase = Phase::Connecting;
    let gen = app.gen;
    app.apply_event(Msg {
        gen,
        ev: GuiEvent::Ui(UiEvent::Welcome {
            virtual_ip: Ipv4Addr::new(10, 99, 0, 1),
            room_code: String::new(),
        }),
    });
    assert_eq!(app.vip, Some(Ipv4Addr::new(10, 99, 0, 1)));
    assert!(app.phase == Phase::Connecting);
    assert!(app.send_target().is_err());
    app.apply_event(Msg {
        gen,
        ev: GuiEvent::TunReady,
    });
    app.apply_event(Msg {
        gen,
        ev: GuiEvent::Listener(Err("port occupied".into())),
    });
    app.apply_event(Msg {
        gen,
        ev: GuiEvent::Rooms(app.probe, Err("unreachable".into())),
    });
    assert!(app.phase == Phase::Connected && app.tun_ready);
    assert!(matches!(app.listener, Some(Err(_))));
    assert!(app.refresh_error.is_some());
    app.clear_session();
    app.apply_event(Msg {
        gen,
        ev: GuiEvent::Listener(Ok(())),
    });
    assert!(app.vip.is_none() && app.listener.is_none());
}

#[test]
fn failed_adapter_releases_session_and_preserves_room_for_retry() {
    let mut app = AraApp::empty();
    app.phase = Phase::Connecting;
    let gen = app.gen;
    app.apply_event(Msg {
        gen,
        ev: GuiEvent::Ui(UiEvent::Welcome {
            virtual_ip: Ipv4Addr::new(10, 99, 0, 1),
            room_code: "ABC234".into(),
        }),
    });
    app.apply_event(Msg {
        gen,
        ev: GuiEvent::Failed("虚拟网卡启动失败".into()),
    });
    app.apply_event(Msg {
        gen,
        ev: GuiEvent::TunReady,
    });
    assert!(app.phase == Phase::Idle && app.vip.is_none() && !app.tun_ready);
    assert_eq!(app.room, "ABC234");
    assert!(app.status_error);
}

#[test]
fn browsing_mode_blocks_both_session_entry_points() {
    let mut app = AraApp::empty();
    app.can_tunnel = false;
    app.apply_event(Msg {
        gen: app.gen,
        ev: GuiEvent::Rooms(app.probe, Ok(vec![])),
    });
    assert!(app.rooms_known && app.server_online && app.tab == Tab::Hall);
    assert!(!app.room_actions_available());
    for direct in [false, true] {
        app.connect(direct);
        assert!(app.phase == Phase::Idle && app.session.is_none());
        assert!(app.status.text.contains("管理员"));
    }
}

#[test]
fn incoming_confirmation_keeps_the_first_request() {
    let mut app = AraApp::empty();
    let incoming = |name: &str| Incoming {
        name: name.into(),
        size: 0,
        source: "10.99.0.2:12345".parse().unwrap(),
        already_saved: false,
    };
    let (first, mut first_result) = tokio::sync::oneshot::channel();
    let (second, mut second_result) = tokio::sync::oneshot::channel();
    let deadline = Instant::now() + Duration::from_secs(60);
    app.apply_event(Msg {
        gen: app.gen,
        ev: GuiEvent::Incoming(incoming("one"), first, deadline),
    });
    app.apply_event(Msg {
        gen: app.gen,
        ev: GuiEvent::Incoming(incoming("two"), second, deadline),
    });
    assert_eq!(second_result.try_recv().unwrap(), Err("receiver busy"));
    assert_eq!(app.incoming.as_ref().unwrap().0.name, "one");
    app.clear_session();
    assert!(matches!(
        first_result.try_recv(),
        Err(tokio::sync::oneshot::error::TryRecvError::Closed)
    ));
}

#[test]
fn timestamp_is_bracketed_datetime() {
    let ts = timestamp();
    assert_eq!(ts.len(), 21, "{ts}");
    let b = ts.as_bytes();
    assert_eq!(b[0], b'[');
    assert_eq!(b[20], b']');
    for (i, c) in b[1..20].iter().enumerate() {
        match i {
            4 | 7 => assert_eq!(*c, b'-'),
            10 => assert_eq!(*c, b' '),
            13 | 16 => assert_eq!(*c, b':'),
            _ => assert!(c.is_ascii_digit()),
        }
    }
}

#[test]
fn room_actions_require_a_server_and_an_idle_session() {
    let mut app = AraApp::empty();
    assert!(app.tab == Tab::Connect);
    app.select_room(true, None);
    app.connect(false);
    assert!(app.session.is_none());
    assert!(app.tab == Tab::Connect);

    app.status_error = false;
    app.apply_event(Msg {
        gen: app.gen,
        ev: GuiEvent::Rooms(app.probe, Ok(vec![])),
    });
    assert!(app.tab == Tab::Hall);
    assert!(app.room_actions_available());
    app.select_room(false, Some("ABC234".into()));
    assert!(app.tab == Tab::Room);
    app.password = "previous room password".into();
    app.error(UiMessage::new("error.join_password", "请输入房间密码"));
    app.select_room(false, Some("DEF567".into()));
    assert!(app.password.is_empty());
    assert!(!app.status_error);
    assert_eq!(app.status.key, "status.online");

    app.phase = Phase::Connected;
    app.select_room(false, Some("ABC234".into()));
    assert_eq!(app.room, "DEF567");
    app.clear_session();
    let prior_probe = app.probe;
    app.reset_probe();
    app.apply_event(Msg {
        gen: app.gen,
        ev: GuiEvent::Rooms(prior_probe, Ok(vec![])),
    });
    assert!(!app.room_actions_available());
    assert!(app.room.is_empty());
}

#[test]
fn direct_connection_validates_its_own_form_before_server_address() {
    let mut app = AraApp::empty();
    app.server.clear();
    app.connect(true);
    assert!(app.status.text.contains("对端地址"));
    assert!(app.session.is_none());
}
