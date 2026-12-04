use std::time::Duration;

use super::*;

#[test]
fn sanitize_rejects_traversal() {
    assert_eq!(sanitize("a.txt").unwrap(), "a.txt");
    assert_eq!(sanitize("./a.txt").unwrap(), "a.txt");
    assert!(sanitize("../a.txt").is_err());
    assert!(sanitize("/etc/passwd").is_err());
    assert!(sanitize("dir/a.txt").is_ok());
}

#[tokio::test]
async fn resume_rejects_checkpoint_with_changed_prefix() {
    let dir = std::env::temp_dir().join(format!("ara-prefix-{:016x}", rand::random::<u64>()));
    tokio::fs::create_dir(&dir).await.unwrap();
    let req = Request {
        name: "test".into(),
        size: 4,
        sha256: "whole-file-hash".into(),
        queue: false,
    };
    let state = dir.join("checkpoint.json");
    let record = Checkpoint {
        size: req.size,
        sha256: req.sha256.clone(),
        offset: 2,
        prefix: format!("{:x}", Sha256::digest(b"ab")),
    };
    tokio::fs::write(&state, serde_json::to_vec(&record).unwrap())
        .await
        .unwrap();
    let partial = dir.join("data.part");
    tokio::fs::write(&partial, b"ax").await.unwrap();
    let mut file = tokio::fs::File::open(partial).await.unwrap();
    let (offset, _) = resume(&mut file, &state, &req, &mut [0; 16]).await.unwrap();
    assert_eq!(offset, 0);
    assert!(!state.exists());
    drop(file);
    tokio::fs::remove_dir_all(dir).await.unwrap();
}

#[tokio::test]
async fn saved_result_survives_broken_acknowledgement() {
    let (mut local, remote) = tokio::io::duplex(16);
    drop(remote);
    let (events, mut received) = tokio::sync::mpsc::unbounded_channel();
    let notify: ReceiveNotify = Arc::new(move |event| events.send(event).unwrap());
    finish(&mut local, "received.txt", &notify, Ok(()))
        .await
        .unwrap();
    assert!(matches!(received.try_recv(), Ok(ReceiveEvent::Saved(name)) if name == "received.txt"));
    assert!(received.try_recv().is_err());
}

#[tokio::test]
async fn destination_isolation_and_lost_ack() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let dir = std::env::temp_dir().join(format!("ara-isolation-{:016x}", rand::random::<u64>()));
    let receiver_dir = dir.clone();
    let server = tokio::spawn(async move {
        serve_listener(listener, receiver_dir, true).await.unwrap();
    });
    let request = |name: &str| Request {
        name: name.to_string(),
        size: 3,
        sha256: format!("{:x}", Sha256::digest(b"new")),
        queue: false,
    };
    async fn offer(address: SocketAddr, req: Request) -> (TcpStream, Reply) {
        let mut connection = TcpStream::connect(address).await.unwrap();
        write_json(&mut connection, &req).await.unwrap();
        let result = read_json(&mut connection).await.unwrap();
        (connection, result)
    }
    async fn data(connection: &mut TcpStream) {
        connection.write_u64(0).await.unwrap();
        connection.write_u32(3).await.unwrap();
        connection.write_all(b"new").await.unwrap();
    }

    tokio::time::timeout(Duration::from_secs(10), async {
        let (mut first, response) = offer(address, request("one")).await;
        assert!(response.accept);
        let (_, duplicate) = offer(address, request("one")).await;
        assert!(!duplicate.accept && duplicate.reason.contains("busy"));
        let (mut other, response) = offer(address, request("two")).await;
        assert!(response.accept);

        // A different application may create the destination while the transfer runs.
        std::fs::write(dir.join("one"), b"original").unwrap();
        data(&mut first).await;
        assert!(!read_json::<Final, _>(&mut first).await.unwrap().ok);
        assert_eq!(std::fs::read(dir.join("one")).unwrap(), b"original");

        data(&mut other).await;
        drop(other);
        loop {
            let (mut retry, response) = offer(address, request("two")).await;
            if response.reason.contains("busy") {
                tokio::time::sleep(Duration::from_millis(10)).await;
                continue;
            }
            assert!(response.accept);
            assert_eq!(response.offset, 3);
            assert!(read_json::<Final, _>(&mut retry).await.unwrap().ok);
            break;
        }
        assert_eq!(std::fs::read(dir.join("two")).unwrap(), b"new");
        assert!(!dir.join(STAGING).join("two").join("data.part").exists());
    })
    .await
    .unwrap();
    server.abort();
    let _ = server.await;
    std::fs::remove_dir_all(dir).unwrap();
}
