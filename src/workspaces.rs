//! Optional split workspace strip for Hyprland (positive numeric workspaces).
//! Read-only IPC worker; dispatches happen only through a user click or scroll.
use super::*;
use gtk::cairo::{RectangleInt, Region};
use std::{
    collections::BTreeSet,
    io::{BufRead, BufReader, Read, Write},
    os::unix::net::UnixStream,
    path::{Path, PathBuf},
};

pub const HEIGHT: i32 = 32;
const CELL: i32 = 34;
const MAX_IDS: usize = 512;

pub fn panel_offset() -> i32 {
    pref("NOTCH_BAR_HEIGHT", HEIGHT, HEIGHT, 96)
}

fn gap_width(trigger: i32) -> i32 {
    trigger.max(106) + 12
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Snapshot {
    ids: Vec<i64>,
    outputs: Vec<Output>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Output {
    x: i64,
    y: i64,
    active: i64,
}

fn valid_id(id: i64) -> bool {
    (1..=i32::MAX as i64).contains(&id)
}

fn seed_ids(raw: &str) -> BTreeSet<i64> {
    raw.split(',')
        .take(MAX_IDS)
        .filter_map(|id| id.trim().parse().ok())
        .filter(|&id| valid_id(id))
        .collect()
}

fn parse_snapshot(monitors: &str, workspaces: &str, seed: &BTreeSet<i64>) -> Option<Snapshot> {
    let monitors: Vec<serde_json::Value> = serde_json::from_str(monitors).ok()?;
    let workspaces: Vec<serde_json::Value> = serde_json::from_str(workspaces).ok()?;
    let outputs: Vec<Output> = monitors
        .iter()
        .filter_map(|m| {
            Some(Output {
                x: m["x"].as_i64()?,
                y: m["y"].as_i64()?,
                active: m["activeWorkspace"]["id"].as_i64()?,
            })
        })
        .collect();
    let mut ids = seed.clone();
    ids.extend(
        workspaces
            .iter()
            .filter_map(|w| w["id"].as_i64())
            .filter(|&id| valid_id(id)),
    );
    // A workspace can be added between the two reads, so always include the
    // currently displayed workspace IDs even if the second list missed one.
    ids.extend(outputs.iter().map(|m| m.active).filter(|&id| valid_id(id)));
    Some(Snapshot {
        ids: ids.into_iter().collect(),
        outputs,
    })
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
pub struct Feed(Arc<Mutex<Snapshot>>);

impl Feed {
    pub fn open() -> Option<Self> {
        let base = socket_dir()?;
        let seed = seed_ids(&std::env::var("NOTCH_WORKSPACE_IDS").unwrap_or_default());
        let state = Arc::new(Mutex::new(Snapshot::default()));
        let tx = Arc::downgrade(&state);
        std::thread::spawn(move || {
            let mut events = None;
            let mut refresh = true;
            let mut last = Instant::now();
            let mut line = String::new();
            while let Some(tx) = tx.upgrade() {
                if refresh || last.elapsed() > Duration::from_secs(2) {
                    let snapshot = query(&base, "j/monitors")
                        .zip(query(&base, "j/workspaces"))
                        .and_then(|(m, w)| parse_snapshot(&m, &w, &seed));
                    if let Some(snapshot) = snapshot {
                        *tx.lock().unwrap() = snapshot;
                    }
                    last = Instant::now();
                }
                drop(tx);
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
                                "workspacev2"
                                    | "createworkspacev2"
                                    | "destroyworkspacev2"
                                    | "moveworkspacev2"
                                    | "focusedmonv2"
                                    | "monitoraddedv2"
                                    | "monitorremoved"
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
                if events.is_none() || refresh {
                    std::thread::sleep(Duration::from_millis(50));
                }
            }
        });
        Some(Self(state))
    }
}

// Use the entire list when possible. If it cannot fit, keep a range around
// the current workspace (so even a very busy desktop remains navigable).
fn layout(ids: &[i64], active: Option<i64>, capacity: usize) -> (&[i64], &[i64]) {
    let n = ids.len().min(capacity.saturating_mul(2));
    let focus = active
        .and_then(|id| ids.binary_search(&id).ok())
        .unwrap_or(0);
    let start = focus.saturating_sub(n / 2).min(ids.len() - n);
    let visible = &ids[start..start + n];
    visible.split_at(visible.len().div_ceil(2))
}

fn neighbor(ids: &[i64], active: Option<i64>, forward: bool) -> Option<i64> {
    if ids.is_empty() {
        return None;
    }
    let n = ids.len();
    let current = active.and_then(|id| ids.binary_search(&id).ok());
    let next = match (current, forward) {
        (Some(i), true) => (i + 1) % n,
        (Some(i), false) => (i + n - 1) % n,
        (None, true) => 0,
        (None, false) => n - 1,
    };
    Some(ids[next])
}

fn dispatch_command(id: i64) -> Option<String> {
    valid_id(id).then(|| format!("hl.dsp.focus({{ workspace = \"{id}\" }})"))
}

fn dispatch(id: i64) {
    if let Some(args) = dispatch_command(id) {
        run("hyprctl", &["dispatch", &args]);
    }
}

fn scroll_action(event: &gdk::EventScroll, accumulator: &Cell<f64>) -> Option<bool> {
    match event.direction() {
        gdk::ScrollDirection::Up | gdk::ScrollDirection::Left => Some(false),
        gdk::ScrollDirection::Down | gdk::ScrollDirection::Right => Some(true),
        gdk::ScrollDirection::Smooth => {
            let (x, y) = event.delta();
            let total = accumulator.get() + if x.abs() > y.abs() { x } else { y };
            if total.abs() >= 1. {
                accumulator.set(0.);
                Some(total > 0.)
            } else {
                accumulator.set(total);
                None
            }
        }
        _ => None,
    }
}

type PanelState = Rc<RefCell<(Vec<i64>, Option<i64>)>>;

fn workspace_button(
    id: i64,
    active: Option<i64>,
    current: PanelState,
    send: Rc<dyn Fn(i64)>,
) -> gtk::Button {
    let press = send.clone();
    let b = button(&id.to_string(), move || press(id));
    b.set_widget_name(&format!("ws-{id}"));
    b.set_tooltip_text(Some(&format!("Workspace {id}")));
    b.set_focus_on_click(false);
    toggle_class(&b, "current", active == Some(id));
    b.add_events(gdk::EventMask::SCROLL_MASK | gdk::EventMask::SMOOTH_SCROLL_MASK);
    let accumulator = Cell::new(0.);
    b.connect_scroll_event(move |_, event| {
        if let Some(direction) = scroll_action(event, &accumulator) {
            let (ids, active) = &*current.borrow();
            if let Some(next) = neighbor(ids, *active, direction) {
                send(next);
            }
        }
        glib::Propagation::Stop
    });
    b
}

pub struct Strip {
    window: gtk::Window,
    refresh: Box<dyn FnMut()>,
}

impl Strip {
    pub fn new(monitor: &gdk::Monitor, feed: Feed) -> Self {
        let window = gtk::Window::new(gtk::WindowType::Toplevel);
        window.set_decorated(false);
        window.set_app_paintable(true);
        window.set_visual(
            gtk::prelude::GtkWindowExt::screen(&window)
                .and_then(|s| s.rgba_visual())
                .as_ref(),
        );
        // GTK owns both pointers for these synchronous layer-shell calls.
        unsafe {
            let ptr = window.to_glib_none().0;
            gtk_layer_init_for_window(ptr);
            gtk_layer_set_namespace(ptr, c"boring-notch-workspaces".as_ptr());
            gtk_layer_set_monitor(ptr, monitor.to_glib_none().0);
            gtk_layer_set_layer(ptr, 3);
            gtk_layer_set_anchor(ptr, 2, 1);
            gtk_layer_set_exclusive_zone(ptr, -1);
        }
        window.connect_draw(|_, ctx| {
            let _ = ctx.save();
            ctx.set_operator(gtk::cairo::Operator::Clear);
            let _ = ctx.paint();
            let _ = ctx.restore();
            glib::Propagation::Proceed
        });
        let row = Row::new(H, 0);
        class(&row, "notch-workspaces");
        row.set_size_request(-1, HEIGHT);
        let left = Row::new(H, 1);
        let right = Row::new(H, 1);
        let gap = gtk::Box::new(H, 0);
        let space = gap_width(pref("NOTCH_TRIGGER", 180, 48, 400));
        let width = monitor.geometry().width().min(960);
        let side = ((width - space) / 2).max(CELL);
        for bank in [&left, &right] {
            bank.set_size_request(side, -1);
            bank.set_valign(gtk::Align::Center);
        }
        gap.set_size_request(space, -1);
        row.add(&left);
        row.add(&gap);
        row.add(&right);
        window.add(&row);
        let state = Rc::new(RefCell::new((Vec::<i64>::new(), None::<i64>)));
        let btns = vec![left.clone(), right.clone()];
        window.connect_size_allocate(move |w, _| {
            let region = Region::create();
            for bank in &btns {
                for b in bank.children() {
                    if let Some((x, y)) = b.translate_coordinates(w, 0, 0) {
                        let _ = region.union_rectangle(&RectangleInt::new(
                            x,
                            y,
                            b.allocated_width(),
                            b.allocated_height(),
                        ));
                    }
                }
            }
            if let Some(surface) = w.window() {
                surface.input_shape_combine_region(&region, 0, 0);
            }
        });
        window.show_all();
        if let Some(surface) = window.window() {
            surface.input_shape_combine_region(&Region::create(), 0, 0);
        }
        let monitor = monitor.clone();
        let mut width_seen = width;
        let mut last = None;
        let refresh = move || {
            let data = feed.0.lock().unwrap().clone();
            let geometry = monitor.geometry();
            let point = (geometry.x() as i64, geometry.y() as i64);
            let width = geometry.width().min(960);
            let side = ((width - space) / 2).max(CELL);
            let capacity = (side / CELL) as usize;
            if width != width_seen {
                left.set_size_request(side, -1);
                right.set_size_request(side, -1);
                width_seen = width;
            }
            let active = data
                .outputs
                .iter()
                .find(|m| (m.x, m.y) == point)
                .map(|m| m.active);
            let (a, b) = layout(&data.ids, active, capacity);
            let key = (a.to_vec(), b.to_vec(), active);
            state.replace((data.ids.clone(), active));
            if last.as_ref() == Some(&key) {
                return;
            }
            // Don't rebuild the buttons just for a CSS state change: preserve
            // the hovered/clicked target while workspace activity changes.
            if last.as_ref().is_some_and(|(l, r, _)| l == a && r == b) {
                for btn in left.children().iter().chain(right.children().iter()) {
                    let id = btn
                        .widget_name()
                        .strip_prefix("ws-")
                        .and_then(|v| v.parse().ok());
                    toggle_class(btn, "current", active.is_some() && active == id);
                }
            } else {
                for (bank, list, pack_right) in [(&left, a, true), (&right, b, false)] {
                    for b in bank.children() {
                        bank.remove(&b);
                    }
                    let iter: Box<dyn Iterator<Item = &i64>> = if pack_right {
                        Box::new(list.iter().rev())
                    } else {
                        Box::new(list.iter())
                    };
                    for &id in iter {
                        let b = workspace_button(id, active, state.clone(), Rc::new(dispatch));
                        if pack_right {
                            bank.pack_end(&b, false, false, 0);
                        } else {
                            bank.pack_start(&b, false, false, 0);
                        }
                    }
                    bank.show_all();
                }
            }
            last = Some(key);
        };
        Self {
            window,
            refresh: Box::new(refresh),
        }
    }

    pub fn tick(&mut self) {
        (self.refresh)()
    }

    pub fn close(&self) {
        self.window.close()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MONITORS: &str = r#"[{"x":0,"y":0,"activeWorkspace":{"id":3}},
        {"x":1920,"y":192,"activeWorkspace":{"id":6}}]"#;
    const WORKSPACES: &str = r#"[{"id":1},{"id":4},{"id":6},{"id":-99}]"#;

    #[test]
    fn splits_dynamic_ids_and_keeps_both_outputs_active_visible() {
        let seed = seed_ids("1,2,3,4,5,5,0,-1,invalid,");
        let s = parse_snapshot(MONITORS, WORKSPACES, &seed).unwrap();
        assert_eq!(s.ids, [1, 2, 3, 4, 5, 6]);
        for (active, expected_left) in [(3, true), (6, false)] {
            let (left, right) = layout(&s.ids, Some(active), 6);
            assert_eq!((left, right), (&[1, 2, 3][..], &[4, 5, 6][..]));
            assert_eq!(left.contains(&active), expected_left);
            assert_eq!(right.contains(&active), !expected_left);
        }
        assert_eq!(
            s.outputs.iter().map(|m| m.active).collect::<Vec<_>>(),
            [3, 6]
        );
        let (left, right) = layout(&s.ids[..5], Some(3), 6);
        assert_eq!((left, right), (&[1, 2, 3][..], &[4, 5][..]));
    }

    #[test]
    fn handles_empty_limited_and_invalid_data() {
        let s = parse_snapshot("[]", "[]", &BTreeSet::new()).unwrap();
        assert_eq!(layout(&s.ids, None, 4), (&[][..], &[][..]));
        assert!(parse_snapshot("{}", WORKSPACES, &BTreeSet::new()).is_none());
        let ids: Vec<i64> = (1..=27).collect();
        for active in [1, 7, 13, 24, 27] {
            let (left, right) = layout(&ids, Some(active), 4);
            assert!(left.contains(&active) || right.contains(&active));
            assert_eq!((left.len(), right.len()), (4, 4));
        }
        assert_eq!(neighbor(&ids, Some(27), true), Some(1));
        assert_eq!(neighbor(&ids, Some(1), false), Some(27));
        assert_eq!(neighbor(&[], None, true), None);
        assert_eq!(
            dispatch_command(3).as_deref(),
            Some("hl.dsp.focus({ workspace = \"3\" })")
        );
        assert!(dispatch_command(-3).is_none());
        assert!(dispatch_command(i64::MAX).is_none());
        assert!(gap_width(180) > 180);
        assert!(gap_width(48) > 92);
    }
}

#[cfg(test)]
#[test]
#[ignore = "requires an isolated GTK Broadway display"]
fn gtk_input_fixture() {
    use glib::translate::{IntoGlib, ToGlibPtrMut};
    assert_eq!(std::env::var("GDK_BACKEND").as_deref(), Ok("broadway"));
    gtk::init().unwrap();
    let seen = Rc::new(RefCell::new(Vec::new()));
    for (x, active) in [(0, 3), (1920, 6)] {
        let snapshot = parse_snapshot(
            r#"[{"x":0,"y":0,"activeWorkspace":{"id":3}},{"x":1920,"y":0,"activeWorkspace":{"id":6}}]"#,
            r#"[{"id":1},{"id":2},{"id":3},{"id":4},{"id":5},{"id":6}]"#,
            &BTreeSet::new(),
        ).unwrap();
        assert_eq!(
            snapshot.outputs.iter().find(|m| m.x == x).unwrap().active,
            active
        );
        let state = Rc::new(RefCell::new((snapshot.ids.clone(), Some(active))));
        let log = seen.clone();
        let emit = Rc::new(move |id| log.borrow_mut().push(id));
        let b = workspace_button(active, Some(active), state.clone(), emit);
        assert!(b.style_context().has_class("current"));
        b.emit_clicked();
        let scroll = |direction: gdk::ScrollDirection, delta: f64| {
            let mut event = gdk::Event::new(gdk::EventType::Scroll);
            // The test owns a live, correctly tagged GDK_SCROLL event here.
            unsafe {
                let ptr: *mut gdk::ffi::GdkEvent = event.to_glib_none_mut().0;
                (*ptr).scroll.direction = direction.into_glib();
                (*ptr).scroll.delta_y = delta;
            }
            assert!(b.emit_by_name::<bool>("scroll-event", &[&event]));
        };
        scroll(gdk::ScrollDirection::Down, 0.);
        scroll(gdk::ScrollDirection::Up, 0.);
        scroll(gdk::ScrollDirection::Smooth, 0.4);
        scroll(gdk::ScrollDirection::Smooth, 0.7);
    }
    assert_eq!(&*seen.borrow(), &[3, 4, 2, 4, 6, 1, 5, 1]);
}
