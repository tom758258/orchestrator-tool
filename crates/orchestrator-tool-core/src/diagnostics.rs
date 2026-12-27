//! Best-effort diagnostics shared by Worker readers and run observers.
//! Only the writer thread may wait for the parent stderr pipe.
use std::{
    io::{self, Write},
    sync::{OnceLock, mpsc},
    thread,
    time::Duration,
};

pub(crate) const CHUNK: usize = 4096;

enum Item {
    Bytes(Box<[u8]>),
    Barrier(mpsc::Sender<()>),
}

// One writer per process, even when a blocked reader outlives several Workers.
// Bound queued data to 1 MiB, including when a single message is very large.
static WRITER: OnceLock<Option<mpsc::SyncSender<Item>>> = OnceLock::new();

fn writer() -> Option<mpsc::SyncSender<Item>> {
    let (tx, rx) = mpsc::sync_channel(256);
    thread::Builder::new()
        .name("diagnostics".into())
        .spawn(move || {
            let mut stderr = io::stderr();
            for item in rx {
                match item {
                    Item::Bytes(bytes) => {
                        let _ = stderr.write_all(&bytes);
                    }
                    Item::Barrier(done) => {
                        let _ = done.send(());
                    }
                }
            }
        })
        .ok()?;
    Some(tx)
}

pub(crate) fn forward(chunk: &[u8]) -> bool {
    debug_assert!(chunk.len() <= CHUNK);
    WRITER
        .get_or_init(writer)
        .as_ref()
        .is_some_and(|tx| tx.try_send(Item::Bytes(chunk.into())).is_ok())
}

/// Skip excess diagnostics rather than waiting for space during execution.
pub fn emit(mut text: &str) {
    while !text.is_empty() {
        let (chunk, rest) = text.split_at(text.floor_char_boundary(CHUNK));
        if !forward(chunk.as_bytes()) {
            break;
        }
        text = rest;
    }
}

/// Give already queued messages time to reach a responsive reader on process
/// exit. Never join a writer that could be blocked by the caller.
pub fn drain(timeout: Duration) {
    if let Some(Some(tx)) = WRITER.get() {
        let (done, received) = mpsc::channel();
        if tx.try_send(Item::Barrier(done)).is_ok() {
            let _ = received.recv_timeout(timeout);
        }
    }
}
