use std::{path::Path, sync::Arc};

use crate::{state::random_hex, Alloc, State};
use anyhow::Result;
use tokio::sync::Mutex;

pub(crate) async fn save_state(state: &Arc<Mutex<State>>, path: &Option<std::path::PathBuf>) {
    if let Some(path) = path {
        let guard = state.clone().lock_owned().await;
        let target = path.clone();
        let result = tokio::task::spawn_blocking(move || {
            let result = write_snapshot(&target, &guard.allocations());
            drop(guard);
            result
        })
        .await;
        match result {
            Ok(Ok(())) => {}
            Ok(Err(error)) => {
                tracing::error!(path = %path.display(), "save room snapshot: {error:#}")
            }
            Err(error) => {
                tracing::error!(path = %path.display(), "room snapshot task failed: {error}")
            }
        }
    }
}

pub(crate) fn write_snapshot(path: &Path, allocations: &[Alloc]) -> Result<()> {
    use std::io::Write;
    let mut pending = path.as_os_str().to_os_string();
    pending.push(format!(".{}.tmp", random_hex(8)));
    let pending = std::path::PathBuf::from(pending);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&pending)?;
    let result = serde_json::to_writer(&mut file, allocations)
        .map_err(std::io::Error::other)
        .and_then(|()| file.flush())
        .and_then(|()| file.sync_all());
    drop(file);
    let result = result.and_then(|()| std::fs::rename(&pending, path));
    if result.is_err() {
        let _ = std::fs::remove_file(&pending);
    }
    result?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn failed_snapshot_write_preserves_previous_snapshot() {
        let dir = std::env::temp_dir().join(format!("ara-snapshot-{}", random_hex(8)));
        std::fs::create_dir(&dir).unwrap();
        let state = dir.join("state.json");
        write_snapshot(&state, &[]).unwrap();
        write_snapshot(&state, &[]).unwrap();
        let lock = std::fs::File::open(&state).unwrap();
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            let _deny_delete = std::fs::OpenOptions::new()
                .read(true)
                .share_mode(1)
                .open(&state)
                .unwrap();
            assert!(write_snapshot(&state, &[]).is_err());
        }
        #[cfg(not(windows))]
        {
            let blocked = dir.join("directory-format");
            std::fs::create_dir(&blocked).unwrap();
            assert!(write_snapshot(&blocked, &[]).is_err());
        }
        drop(lock);
        assert_eq!(std::fs::read_to_string(&state).unwrap(), "[]");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
