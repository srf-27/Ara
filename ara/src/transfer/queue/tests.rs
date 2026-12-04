use std::net::SocketAddr;

use sha2::{Digest, Sha256};
use tokio::{io::AsyncWriteExt, net::TcpListener, time::timeout};

use super::*;
use crate::transfer::{
    self,
    wire::{read_json, Final, Request},
    SendStage,
};

#[test]
fn capacity_expiry_and_stale_clicks() {
    let inbox = Inbox::default();
    let source = "127.0.0.1".parse().unwrap();
    let tickets: Vec<_> = (0..5)
        .map(|_| inbox.register("same".into(), source, 3, true).unwrap())
        .collect();
    assert!(inbox.register("busy".into(), source, 3, true).is_none());
    let expired_id = tickets[2].id;
    inbox
        .0
        .lock()
        .unwrap()
        .records
        .iter_mut()
        .find(|entry| entry.receipt.id == expired_id)
        .unwrap()
        .deadline = Instant::now();
    inbox.decide(expired_id, InboxAction::Accept);
    assert_eq!(inbox.snapshot().0[2].state, State::Expired);
    inbox.decide(tickets[0].id, InboxAction::Reject);
    let newer = inbox.register("same".into(), source, 3, true).unwrap();
    inbox.decide(expired_id, InboxAction::Accept);
    let (records, notifications) = inbox.snapshot();
    assert_eq!(records.len(), 5);
    assert_eq!(
        (records[0].id, records[0].state),
        (newer.id, State::Pending)
    );
    assert!(!records.iter().any(|receipt| receipt.id == expired_id));
    assert_eq!(notifications.len(), 1);
}

async fn offer(address: SocketAddr, name: &str, queue: bool) -> TcpStream {
    let mut stream = TcpStream::connect(address).await.unwrap();
    write_json(
        &mut stream,
        &Request {
            name: name.into(),
            size: 3,
            sha256: format!("{:x}", Sha256::digest(b"new")),
            queue,
        },
    )
    .await
    .unwrap();
    stream
}

async fn response(stream: &mut TcpStream) -> Reply {
    timeout(Duration::from_secs(1), read_json(stream))
        .await
        .unwrap()
        .unwrap()
}

async fn pending(inbox: &Inbox, name: &str) -> u64 {
    timeout(Duration::from_secs(1), async {
        loop {
            if let Some(receipt) = inbox
                .snapshot()
                .0
                .iter()
                .find(|receipt| receipt.name == name && receipt.state == State::Pending)
            {
                return receipt.id;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap()
}

async fn send_source(
    address: SocketAddr,
    path: std::path::PathBuf,
) -> (
    tokio::task::JoinHandle<Result<()>>,
    mpsc::UnboundedReceiver<SendStage>,
) {
    let (tx, mut rx) = mpsc::unbounded_channel();
    let task = tokio::spawn(async move {
        transfer::send_with(address, path, |stage| {
            let _ = tx.send(stage);
        })
        .await
    });
    assert_eq!(next_stage(&mut rx).await, SendStage::AwaitingAcceptance);
    (task, rx)
}

async fn next_stage(rx: &mut mpsc::UnboundedReceiver<SendStage>) -> SendStage {
    timeout(Duration::from_secs(1), rx.recv())
        .await
        .unwrap()
        .unwrap()
}

#[tokio::test]
async fn wire_queue_receipts_and_next_after_failure() {
    let root = std::env::temp_dir().join(format!("ara-queue-{:016x}", rand::random::<u64>()));
    tokio::fs::create_dir(&root).await.unwrap();
    let dir = root.join("receive");
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let inbox = Inbox::default();
    let server = tokio::spawn(transfer::serve_queued(
        listener,
        dir.clone(),
        inbox.clone(),
        Arc::new(|_| {}),
    ));
    let upload = root.join("first-offered");
    tokio::fs::write(&upload, b"saved").await.unwrap();
    let (first, mut first_stages) = send_source(address, upload).await;
    let first_id = pending(&inbox, "first-offered").await;

    let mut blocker = offer(address, "second-offered", true).await;
    let blocker_id = pending(&inbox, "second-offered").await;
    inbox.decide(blocker_id, InboxAction::Accept);
    assert_eq!(
        response(&mut blocker).await.status,
        Some(ReplyStatus::Queued)
    );
    assert!(response(&mut blocker).await.accept);
    inbox.decide(first_id, InboxAction::Accept);
    assert_eq!(next_stage(&mut first_stages).await, SendStage::Queued);

    let upload = root.join("cancelled");
    tokio::fs::write(&upload, b"cancelled").await.unwrap();
    let (cancelled, mut cancelled_stages) = send_source(address, upload).await;
    let cancelled_id = pending(&inbox, "cancelled").await;
    inbox.decide(cancelled_id, InboxAction::Accept);
    assert_eq!(next_stage(&mut cancelled_stages).await, SendStage::Queued);
    inbox.decide(cancelled_id, InboxAction::Cancel);
    assert_eq!(
        next_stage(&mut cancelled_stages).await,
        SendStage::Cancelled
    );
    assert!(cancelled.await.unwrap().is_err());

    let mut lost = offer(address, "lost", true).await;
    let lost_id = pending(&inbox, "lost").await;
    inbox.decide(lost_id, InboxAction::Accept);
    assert_eq!(response(&mut lost).await.status, Some(ReplyStatus::Queued));
    drop(lost);
    let mut legacy = offer(address, "old", false).await;
    let rejected = response(&mut legacy).await;
    assert!(rejected.status.is_none() && rejected.reason.contains("busy"));

    let upload = root.join("expired");
    tokio::fs::write(&upload, b"expired").await.unwrap();
    let (expired, mut expired_stages) = send_source(address, upload).await;
    let expired_id = pending(&inbox, "expired").await;
    inbox.expire(expired_id);
    assert_eq!(next_stage(&mut expired_stages).await, SendStage::Expired);
    assert!(expired.await.unwrap().is_err());
    inbox.decide(expired_id, InboxAction::Accept);

    // Keep the first sender queued through a heartbeat before the slot fails.
    tokio::time::sleep(KEEP_ALIVE + Duration::from_millis(100)).await;
    assert!(first_stages.try_recv().is_err());
    assert!(!dir.join("first-offered").exists());
    blocker.write_u64(0).await.unwrap();
    blocker.write_u32(3).await.unwrap();
    blocker.write_all(b"bad").await.unwrap();
    let final_receipt: Final = timeout(Duration::from_secs(1), read_json(&mut blocker))
        .await
        .unwrap()
        .unwrap();
    assert!(!final_receipt.ok);
    assert_eq!(next_stage(&mut first_stages).await, SendStage::Sending);
    assert_eq!(next_stage(&mut first_stages).await, SendStage::Verifying);
    timeout(Duration::from_secs(1), first)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(
        tokio::fs::read(dir.join("first-offered")).await.unwrap(),
        b"saved"
    );
    assert!(!dir.join("second-offered").exists());
    let states: Vec<_> = inbox
        .snapshot()
        .0
        .into_iter()
        .map(|receipt| (receipt.id, receipt.state))
        .collect();
    for item in [
        (blocker_id, State::Failed),
        (first_id, State::Saved),
        (lost_id, State::Disconnected),
        (cancelled_id, State::Cancelled),
        (expired_id, State::Expired),
    ] {
        assert!(states.contains(&item), "{states:?}");
    }

    let mut legacy = offer(address, "old", false).await;
    inbox.decide(pending(&inbox, "old").await, InboxAction::Accept);
    let accepted = response(&mut legacy).await;
    assert!(accepted.accept && accepted.status.is_none());
    legacy.write_u64(0).await.unwrap();
    legacy.write_u32(3).await.unwrap();
    legacy.write_all(b"new").await.unwrap();
    assert!(
        timeout(Duration::from_secs(1), read_json::<Final, _>(&mut legacy))
            .await
            .unwrap()
            .unwrap()
            .ok
    );
    assert_eq!(tokio::fs::read(dir.join("old")).await.unwrap(), b"new");
    server.abort();
    let _ = server.await;
    tokio::fs::remove_dir_all(root).await.unwrap();
}
