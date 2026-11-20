use std::{
    io::Write,
    net::{Ipv4Addr, SocketAddr, TcpListener},
    path::{Path, PathBuf},
    process::{Child, Output, Stdio},
    time::Duration,
};

use tokio::{
    net::TcpStream,
    process::Command,
    time::{sleep, timeout},
};

const DEADLINE: Duration = Duration::from_secs(10);

struct Transfer {
    dir: PathBuf,
    source: PathBuf,
    address: SocketAddr,
    receiver: Option<Child>,
}

impl Transfer {
    fn new(bytes: &[u8]) -> Self {
        let dir = std::env::temp_dir().join(format!("ara-test-{:016x}", rand::random::<u64>()));
        std::fs::create_dir(&dir).unwrap();
        let source = dir.join("payload.bin");
        std::fs::write(&source, bytes).unwrap();
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        Self {
            dir,
            source,
            address: listener.local_addr().unwrap(),
            receiver: None,
        }
    }

    fn cli(&self) -> Command {
        let mut cli = Command::new(env!("CARGO_BIN_EXE_ara"));
        cli.current_dir(&self.dir)
            .env("APPDATA", &self.dir)
            .env("HOME", &self.dir)
            .kill_on_drop(true);
        cli
    }

    async fn listen(&mut self, answer: Option<&[u8]>) {
        let mut cli = std::process::Command::new(env!("CARGO_BIN_EXE_ara"));
        cli.current_dir(&self.dir)
            .env("APPDATA", &self.dir)
            .env("HOME", &self.dir)
            .args(["recv", "--dir"])
            .arg(self.dir.join("received"))
            .args(["--port", &self.address.port().to_string()])
            .stdin(Stdio::piped())
            .stdout(Stdio::null());
        if answer.is_none() {
            cli.arg("--auto-accept");
        }
        let mut receiver = cli.spawn().unwrap();
        if let Some(answer) = answer {
            receiver.stdin.take().unwrap().write_all(answer).unwrap();
        }
        self.receiver = Some(receiver);
        timeout(DEADLINE, async {
            while TcpStream::connect(self.address).await.is_err() {
                sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("receive listener did not start");
    }

    fn sender(&self) -> Command {
        let mut cli = self.cli();
        cli.args(["send", "--to", &self.address.to_string(), "--file"])
            .arg(&self.source);
        cli
    }

    async fn send(&self) -> Output {
        timeout(DEADLINE, self.sender().output())
            .await
            .expect("sender did not finish")
            .unwrap()
    }

    fn destination(&self) -> PathBuf {
        self.dir.join("received/payload.bin")
    }

    fn state_file(&self) -> PathBuf {
        self.dir
            .join("received/.ara-transfers/payload.bin/checkpoint.json")
    }
}

impl Drop for Transfer {
    fn drop(&mut self) {
        if let Some(mut receiver) = self.receiver.take() {
            let _ = receiver.kill();
            let _ = receiver.wait();
        }
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn assert_success(output: Output) {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

async fn partial_write(state: &Path, total: u64) {
    timeout(DEADLINE, async {
        loop {
            if let Ok(text) = std::fs::read_to_string(state) {
                if let Ok(record) = serde_json::from_str::<serde_json::Value>(&text) {
                    if record["offset"]
                        .as_u64()
                        .is_some_and(|n| n > 0 && n < total)
                    {
                        return;
                    }
                }
            }
            sleep(Duration::from_millis(2)).await;
        }
    })
    .await
    .expect("receiver did not checkpoint a partial transfer");
}

#[tokio::test]
async fn accept_preserves_all_bytes() {
    let bytes = rand::random::<[u8; 32]>().repeat(7_001);
    let mut transfer = Transfer::new(&bytes);
    transfer.listen(Some(b"y\n")).await;
    assert_success(transfer.send().await);
    assert_eq!(std::fs::read(transfer.destination()).unwrap(), bytes);
}

#[tokio::test]
async fn reject_leaves_existing_file_intact() {
    let mut transfer = Transfer::new(b"new contents");
    let destination = transfer.destination();
    std::fs::create_dir(destination.parent().unwrap()).unwrap();
    std::fs::write(&destination, b"original").unwrap();
    transfer.listen(Some(b"n\n")).await;
    let result = transfer.send().await;
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("receiver rejected"));
    assert_eq!(std::fs::read(destination).unwrap(), b"original");
}

#[tokio::test]
async fn empty_file_completes() {
    let mut transfer = Transfer::new(b"");
    transfer.listen(None).await;
    assert_success(transfer.send().await);
    assert_eq!(std::fs::metadata(transfer.destination()).unwrap().len(), 0);
}

#[tokio::test]
async fn interrupted_send_resumes_without_overwriting_prefix() {
    let mut bytes = vec![0; 32 * 1024 * 1024];
    rand::RngCore::fill_bytes(&mut rand::thread_rng(), &mut bytes);
    let mut transfer = Transfer::new(&bytes);
    transfer.listen(None).await;
    let mut sender = transfer.sender().spawn().unwrap();
    partial_write(&transfer.state_file(), bytes.len() as u64).await;
    sender.kill().await.unwrap();
    sleep(Duration::from_millis(150)).await;
    assert!(!transfer.destination().exists());
    let partial = std::fs::metadata(transfer.state_file().with_file_name("data.part"))
        .unwrap()
        .len();
    assert!(
        (1..bytes.len() as u64).contains(&partial),
        "expected partial file, got {partial}"
    );
    let result = transfer.send().await;
    let received = std::fs::read(transfer.destination()).unwrap();
    assert!(
        result.status.success() && bytes == received,
        "retry failed after {partial} bytes; final length {}; {}",
        received.len(),
        String::from_utf8_lossy(&result.stderr),
    );
}
