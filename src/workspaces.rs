//! Read-only workspace count for the playback clearance zone; the bar still
//! owns the workspace UI, behavior and keyboard bindings.
use super::*;
use std::{
    collections::BTreeSet,
    io::{BufRead, BufReader, Read, Write},
    os::unix::net::UnixStream,
    path::{Path, PathBuf},
};

pub fn bar_height() -> i32 {
    pref("NOTCH_BAR_HEIGHT", 30, 24, 96)
}

fn seed_ids(raw: &str) -> BTreeSet<i64> {
    raw.split(',')
        .take(512)
        .filter_map(|id| id.trim().parse().ok())
        .filter(|&id| (1..=i32::MAX as i64).contains(&id))
        .collect()
}

fn count_workspaces(json: &str, persistent: &BTreeSet<i64>) -> Option<usize> {
    let items: Vec<serde_json::Value> = serde_json::from_str(json).ok()?;
    let mut ids = persistent.clone();
    for item in &items {
        if item["name"]
            .as_str()
            .is_some_and(|name| name.starts_with("special"))
        {
            continue;
        }
        if let Some(id) = item["id"].as_i64().filter(|&id| id != 0) {
            ids.insert(id);
        }
    }
    Some(ids.len())
}

fn query(base: &Path, request: &str) -> Option<String> {
    let mut socket = UnixStream::connect(base.join(".socket.sock")).ok()?;
    socket
        .set_read_timeout(Some(Duration::from_millis(500)))
        .ok()?;
    socket
        .set_write_timeout(Some(Duration::from_millis(250)))
        .ok()?;
    socket.write_all(request.as_bytes()).ok()?;
    let mut result = String::new();
    socket.take(1_048_576).read_to_string(&mut result).ok()?;
    Some(result)
}

fn socket_dir() -> Option<PathBuf> {
    let session = std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE")?;
    let dir = glib::user_runtime_dir().join("hypr").join(session);
    dir.is_dir().then_some(dir)
}

#[derive(Clone)]
pub struct Feed(Arc<AtomicUsize>);

impl Feed {
    pub fn open() -> Option<Self> {
        let base = socket_dir()?;
        let seed = seed_ids(&std::env::var("NOTCH_WORKSPACE_IDS").unwrap_or_default());
        let count = Arc::new(AtomicUsize::new(0));
        let weak = Arc::downgrade(&count);
        std::thread::spawn(move || {
            let mut events = None;
            let mut refresh = true;
            let mut last = Instant::now();
            let mut line = String::new();
            while let Some(count) = weak.upgrade() {
                if refresh || last.elapsed() > Duration::from_secs(2) {
                    let total = query(&base, "j/workspaces")
                        .and_then(|data| count_workspaces(&data, &seed));
                    // 0 is unknown/unavailable; a healthy count can be zero.
                    count.store(total.map_or(0, |n| n + 1), Ordering::Relaxed);
                    last = Instant::now();
                }
                drop(count);
                if events.is_none() {
                    events = UnixStream::connect(base.join(".socket2.sock"))
                        .ok()
                        .and_then(|s| {
                            s.set_read_timeout(Some(Duration::from_millis(200))).ok()?;
                            Some(BufReader::new(s))
                        });
                }
                line.clear();
                refresh = false;
                if let Some(reader) = events.as_mut() {
                    match reader.read_line(&mut line) {
                        Ok(0) => events = None,
                        Ok(_) => {
                            let kind = line.split_once(">>").map_or("", |(kind, _)| kind);
                            refresh = matches!(
                                kind,
                                "createworkspacev2"
                                    | "destroyworkspacev2"
                                    | "renameworkspace"
                                    | "moveworkspacev2"
                            );
                        }
                        Err(e)
                            if matches!(
                                e.kind(),
                                std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                            ) => {}
                        Err(_) => events = None,
                    }
                }
                if events.is_none() {
                    std::thread::sleep(Duration::from_millis(100));
                }
            }
        });
        Some(Self(count))
    }

    pub fn count(&self) -> Option<usize> {
        self.0.load(Ordering::Relaxed).checked_sub(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workspaces_include_empty_configured_slots_and_named_desks_but_not_special() {
        let seed = seed_ids("1,2,3,4,5,5,0,-1,oops");
        assert_eq!(seed.len(), 5);
        assert_eq!(
            count_workspaces(
                r#"[{"id":3,"name":"3"},{"id":6,"name":"6"},{"id":-44,"name":"desk"},{"id":-98,"name":"special:work"}]"#,
                &seed
            ),
            Some(7)
        );
        assert_eq!(count_workspaces("[]", &seed), Some(5));
        assert!(count_workspaces("{}", &seed).is_none());
    }
}
