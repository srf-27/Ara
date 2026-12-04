use std::{
    collections::VecDeque,
    future::Future,
    net::IpAddr,
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use anyhow::{bail, Context, Result};
use serde::Serialize;
use tokio::{io::AsyncReadExt, net::TcpStream, sync::mpsc};

use super::{
    wire::{write_json, Reply, ReplyStatus},
    KEEP_ALIVE, KEEP_ALIVE_TIMEOUT,
};

const CAPACITY: usize = 5;
const CONFIRMATION_TIME: Duration = Duration::from_secs(60);

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum State {
    Pending,
    Queued,
    Receiving,
    Saved,
    Rejected,
    Expired,
    Cancelled,
    Disconnected,
    Failed,
    Busy,
}

#[derive(Clone, Serialize)]
pub struct Receipt {
    id: u64,
    name: String,
    source: IpAddr,
    size: u64,
    received: u64,
    state: State,
    seconds: u64,
    detail: Option<String>,
}

pub enum InboxAction {
    Accept,
    Reject,
    Cancel,
}

struct Entry {
    receipt: Receipt,
    deadline: Instant,
    finished: Option<Instant>,
    modern: bool,
    events: mpsc::UnboundedSender<State>,
}

impl Entry {
    fn set(&mut self, state: State) {
        self.receipt.state = state;
        if !matches!(state, State::Pending | State::Queued | State::Receiving) {
            self.finished = Some(Instant::now());
        }
        let _ = self.events.send(state);
    }
}

#[derive(Default)]
struct Entries {
    records: VecDeque<Entry>,
    queue: VecDeque<u64>,
    notifications: Vec<Receipt>,
    last_id: u64,
    slot: Option<u64>,
}

impl Entries {
    fn advance(&mut self) {
        if self.slot.is_none() {
            while let Some(id) = self.queue.pop_front() {
                if let Some(entry) = self
                    .records
                    .iter_mut()
                    .find(|entry| entry.receipt.id == id && entry.receipt.state == State::Queued)
                {
                    self.slot = Some(id);
                    entry.set(State::Receiving);
                    break;
                }
            }
        }
    }
}

#[derive(Clone, Default)]
pub struct Inbox(Arc<Mutex<Entries>>);

impl Inbox {
    pub(super) fn register(
        &self,
        name: String,
        source: IpAddr,
        size: u64,
        modern: bool,
    ) -> Option<Ticket> {
        let mut inbox = self.0.lock().unwrap();
        if !modern && inbox.slot.is_some() {
            return None;
        }
        if inbox.records.len() == CAPACITY {
            let (index, _) = inbox
                .records
                .iter()
                .enumerate()
                .filter_map(|(index, entry)| Some((index, entry.finished?)))
                .min_by_key(|(_, finished)| *finished)?;
            inbox.records.remove(index);
        }
        inbox.last_id += 1;
        let id = inbox.last_id;
        let deadline = Instant::now() + CONFIRMATION_TIME;
        let (events, changes) = mpsc::unbounded_channel();
        let receipt = Receipt {
            id,
            name,
            source,
            size,
            received: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs(),
            state: State::Pending,
            seconds: CONFIRMATION_TIME.as_secs(),
            detail: None,
        };
        inbox.notifications.push(receipt.clone());
        inbox.records.push_front(Entry {
            receipt,
            deadline,
            finished: None,
            modern,
            events,
        });
        Some(Ticket {
            inbox: self.clone(),
            id,
            deadline,
            modern,
            changes,
        })
    }

    pub fn decide(&self, id: u64, action: InboxAction) {
        let mut inbox = self.0.lock().unwrap();
        let slot_taken = inbox.slot.is_some();
        let Some(entry) = inbox
            .records
            .iter_mut()
            .find(|entry| entry.receipt.id == id)
        else {
            return;
        };
        match (entry.receipt.state, action) {
            (State::Pending, _) if Instant::now() >= entry.deadline => entry.set(State::Expired),
            (State::Pending, InboxAction::Accept) if !entry.modern && slot_taken => {
                entry.set(State::Busy)
            }
            (State::Pending, InboxAction::Accept) => {
                entry.set(State::Queued);
                inbox.queue.push_back(id);
                inbox.advance();
            }
            (State::Pending, InboxAction::Reject) => entry.set(State::Rejected),
            (State::Queued, InboxAction::Cancel) => {
                entry.set(State::Cancelled);
                inbox.queue.retain(|queued| *queued != id);
            }
            _ => {}
        }
    }

    fn expire(&self, id: u64) {
        let mut inbox = self.0.lock().unwrap();
        if let Some(entry) = inbox
            .records
            .iter_mut()
            .find(|entry| entry.receipt.id == id && entry.receipt.state == State::Pending)
        {
            entry.set(State::Expired);
        }
    }

    pub fn snapshot(&self) -> (Vec<Receipt>, Vec<Receipt>) {
        let mut inbox = self.0.lock().unwrap();
        let now = Instant::now();
        let receipts = inbox
            .records
            .iter()
            .map(|entry| {
                let mut receipt = entry.receipt.clone();
                receipt.seconds = if receipt.state == State::Pending {
                    let remaining = entry.deadline.saturating_duration_since(now);
                    remaining.as_secs() + u64::from(remaining.subsec_nanos() > 0)
                } else {
                    0
                };
                receipt
            })
            .collect();
        (receipts, std::mem::take(&mut inbox.notifications))
    }
}

pub(super) struct Ticket {
    inbox: Inbox,
    id: u64,
    deadline: Instant,
    modern: bool,
    changes: mpsc::UnboundedReceiver<State>,
}

impl Ticket {
    pub(super) async fn wait(&mut self, stream: &mut TcpStream) -> Result<Option<&'static str>> {
        let mut accepted = false;
        let mut heartbeat = heartbeat_timer();
        loop {
            tokio::select! {
                biased;
                state = self.changes.recv() => match state.context("receive request closed")? {
                    State::Queued => {
                        if self.modern {
                            progress(stream, ReplyStatus::Queued).await?;
                        }
                        accepted = true;
                        heartbeat.reset();
                    }
                    State::Receiving => return Ok(None),
                    end @ (State::Rejected | State::Expired | State::Cancelled | State::Busy) => {
                        let (reason, status) = match end {
                            State::Rejected => ("rejected", ReplyStatus::Rejected),
                            State::Expired => ("acceptance timed out", ReplyStatus::Expired),
                            State::Cancelled => ("receiver cancelled", ReplyStatus::Cancelled),
                            _ => ("receiver busy; retry", ReplyStatus::Busy),
                        };
                        super::receive::reply(stream, Err(reason), self.modern.then_some(status)).await?;
                        return Ok(Some(reason));
                    }
                    _ => bail!("receive request closed"),
                },
                _ = tokio::time::sleep_until(self.deadline.into()), if !accepted => {
                    self.inbox.expire(self.id);
                }
                result = stream.read_u8() => {
                    result?;
                    bail!("unexpected data before transfer");
                }
                _ = heartbeat.tick(), if accepted && self.modern => ping(stream).await?,
            }
        }
    }

    pub(super) fn finish(&self, state: State, detail: Option<String>) {
        let mut inbox = self.inbox.0.lock().unwrap();
        if let Some(entry) = inbox
            .records
            .iter_mut()
            .find(|entry| entry.receipt.id == self.id)
        {
            if entry.finished.is_none() {
                entry.receipt.detail = detail;
                entry.set(state);
            }
        }
        inbox.queue.retain(|id| *id != self.id);
        if inbox.slot == Some(self.id) {
            inbox.slot = None;
            inbox.advance();
        }
    }
}

impl Drop for Ticket {
    fn drop(&mut self) {
        self.finish(State::Disconnected, None);
    }
}

fn heartbeat_timer() -> tokio::time::Interval {
    let mut interval =
        tokio::time::interval_at(tokio::time::Instant::now() + KEEP_ALIVE, KEEP_ALIVE);
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    interval
}

async fn progress(stream: &mut TcpStream, status: ReplyStatus) -> Result<()> {
    tokio::time::timeout(
        KEEP_ALIVE_TIMEOUT,
        write_json(
            stream,
            &Reply {
                accept: false,
                offset: 0,
                reason: String::new(),
                status: Some(status),
            },
        ),
    )
    .await
    .context("send transfer status timed out")?
}

async fn ping(stream: &mut TcpStream) -> Result<()> {
    progress(stream, ReplyStatus::KeepAlive).await?;
    let pong = tokio::time::timeout(KEEP_ALIVE_TIMEOUT, stream.read_u8())
        .await
        .context("queued sender did not respond")??;
    if pong != 0 {
        bail!("unexpected response from queued sender");
    }
    Ok(())
}

pub(super) async fn while_preparing<T>(
    stream: &mut TcpStream,
    work: impl Future<Output = Result<T>>,
) -> Result<T> {
    tokio::pin!(work);
    let mut heartbeat = heartbeat_timer();
    loop {
        tokio::select! {
            result = &mut work => return result,
            result = stream.read_u8() => {
                result?;
                bail!("unexpected data before transfer");
            }
            _ = heartbeat.tick() => ping(stream).await?,
        }
    }
}

#[cfg(test)]
mod tests;
