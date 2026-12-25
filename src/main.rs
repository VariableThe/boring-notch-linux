mod compact;
mod shelf;
mod workspaces;
use shelf::*;
mod devices;
use devices::*;
mod design;
mod playback;
use design::*;
mod extras;
mod todoist;
use extras::*;
use glib::translate::ToGlibPtr;
use gtk::{
    gdk, gio, glib,
    prelude::*,
    Box as Row,
    Orientation::{Horizontal as H, Vertical as V},
};
use std::{
    cell::{Cell, RefCell},
    process::{Command, Stdio},
    rc::Rc,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};

#[link(name = "gtk-layer-shell")]
extern "C" {
    fn gtk_layer_is_supported() -> i32;
    fn gtk_layer_init_for_window(w: *mut gtk::ffi::GtkWindow);
    fn gtk_layer_set_monitor(w: *mut gtk::ffi::GtkWindow, m: *mut gdk::ffi::GdkMonitor);
    fn gtk_layer_set_layer(w: *mut gtk::ffi::GtkWindow, layer: i32);
    fn gtk_layer_set_anchor(w: *mut gtk::ffi::GtkWindow, edge: i32, yes: i32);
    fn gtk_layer_set_exclusive_zone(w: *mut gtk::ffi::GtkWindow, zone: i32);
    fn gtk_layer_set_namespace(w: *mut gtk::ffi::GtkWindow, name: *const std::ffi::c_char);
}
fn run(cmd: &str, args: &[&str]) {
    if let Ok(mut child) = Command::new(cmd).args(args).stdout(Stdio::null()).spawn() {
        std::thread::spawn(move || child.wait());
    }
}
fn read(cmd: &str, args: &[&str]) -> String {
    output(Command::new(cmd).args(args))
}
fn output(cmd: &mut Command) -> String {
    cmd.output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| {
            String::from_utf8_lossy(&o.stdout)
                .trim_end_matches('\n')
                .to_owned()
        })
        .unwrap_or_default()
}
#[derive(Clone, Default)]
struct Media {
    player: String,
    playing: bool,
    title: String,
    artist: String,
    art: String,
    pos: f64,
    len: f64,
    volume: f64,
    mute: bool,
}
fn parse(raw: &str, volume: &str) -> Media {
    let rows: Vec<_> = raw
        .lines()
        .map(|s| s.split('\x1f').collect::<Vec<_>>())
        .filter(|s| s.len() == 7)
        .collect();
    let mut m = Media {
        volume: volume
            .split_whitespace()
            .nth(1)
            .and_then(|v| v.parse().ok())
            .unwrap_or_default(),
        mute: volume.contains("MUTED"),
        ..Default::default()
    };
    if let Some(r) = rows.iter().find(|r| r[1] == "Playing").or(rows.first()) {
        m.player = r[0].into();
        m.playing = r[1] == "Playing";
        m.title = r[2].into();
        m.artist = r[3].into();
        m.art = r[4].into();
        m.pos = r[5].parse::<f64>().unwrap_or_default() / 1e6;
        m.len = r[6].parse::<f64>().unwrap_or_default() / 1e6;
    }
    m
}
#[derive(Default, Clone)]
struct Services {
    keys: Rc<Cell<[usize; 5]>>,
    favorites: Rc<RefCell<Vec<String>>>,
    source: Arc<Mutex<String>>,
    players: Arc<Mutex<Vec<String>>>,
    color: Rc<Cell<(u8, u8, u8)>>,
    opts: Rc<RefCell<Vec<String>>>,
    offset: Rc<Cell<i32>>,
    reminders: Rc<RefCell<Vec<String>>>,
    count: Arc<AtomicUsize>,
    media: Arc<Mutex<Media>>,
    art: Rc<RefCell<Option<gtk::gdk_pixbuf::Pixbuf>>>,
    art_revision: Rc<Cell<u64>>,
    media_worker: Rc<RefCell<Option<std::thread::Thread>>>,
    files: Rc<RefCell<Vec<String>>>,
    timer: Rc<RefCell<Clock>>,
}
impl Services {
    fn refresh_media(&self) {
        if let Some(worker) = self.media_worker.borrow().as_ref() {
            worker.unpark()
        }
    }

    fn poll(&self) -> Option<gio::DBusConnection> {
        // MPRIS emits notifications even when every panel is closed. Keep a
        // slow fallback for players that occasionally skip a notification.
        let bus = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE).ok();
        let (players, source) = (self.players.clone(), self.source.clone());
        let (count, media) = (self.count.clone(), self.media.clone());
        let idle_ms = if bus.is_some() { 10000 } else { 1200 };
        let worker = std::thread::spawn(move || loop {
            let raw=read("playerctl",&["-a","metadata","-f","{{playerInstance}}\x1f{{status}}\x1f{{title}}\x1f{{artist}}\x1f{{mpris:artUrl}}\x1f{{position}}\x1f{{mpris:length}}"]);
            let expanded = count.load(Ordering::Relaxed) > 0;
            let vol = if expanded {
                read("wpctl", &["get-volume", "@DEFAULT_AUDIO_SINK@"])
            } else {
                String::new()
            };
            let selected = source.lock().unwrap().clone();
            *players.lock().unwrap() = raw
                .lines()
                .filter_map(|l| l.split_once('\x1f').map(|(id, _)| id.to_owned()))
                .collect();
            let data = raw
                .lines()
                .find(|line| line.split('\x1f').next() == Some(&selected))
                .unwrap_or(&raw);
            let mut fresh = parse(data, &vol);
            {
                let mut current = media.lock().unwrap();
                if !expanded {
                    fresh.volume = current.volume;
                    fresh.mute = current.mute;
                }
                *current = fresh;
            }
            // Coalesce bursts rather than spawning a process for every signal.
            std::thread::sleep(Duration::from_millis(100));
            std::thread::park_timeout(Duration::from_millis(if expanded { 550 } else { idle_ms }));
        });
        *self.media_worker.borrow_mut() = Some(worker.thread().clone());
        if let Some(b) = &bus {
            let notify = worker.thread().clone();
            b.signal_subscribe(
                None,
                Some("org.freedesktop.DBus.Properties"),
                Some("PropertiesChanged"),
                Some("/org/mpris/MediaPlayer2"),
                Some("org.mpris.MediaPlayer2.Player"),
                gio::DBusSignalFlags::NONE,
                move |_, _, _, _, _, v| {
                    if v.type_().as_str() != "(sa{sv}as)" {
                        return;
                    }
                    let changes = v.child_value(1);
                    if (0..changes.n_children()).any(|i| {
                        matches!(
                            changes.child_value(i).child_value(0).str(),
                            Some("PlaybackStatus" | "Metadata")
                        )
                    }) || v.child_value(2).n_children() > 0
                    {
                        notify.unpark()
                    }
                },
            );
            let notify = worker.thread().clone();
            b.signal_subscribe(
                Some("org.freedesktop.DBus"),
                Some("org.freedesktop.DBus"),
                Some("NameOwnerChanged"),
                Some("/org/freedesktop/DBus"),
                Some("org.mpris.MediaPlayer2"),
                gio::DBusSignalFlags::MATCH_ARG0_NAMESPACE,
                move |_, _, _, _, _, _| notify.unpark(),
            );
            self.refresh_media();
        }
        bus
    }
}
#[derive(Default)]
struct Clock {
    total: u64,
    left: u64,
    end: Option<Instant>,
}
impl Clock {
    fn reset(&mut self, s: u64) {
        self.total = s;
        self.left = s;
        self.end = None
    }
    fn toggle(&mut self) {
        if self.end.take().is_none() {
            if self.left == 0 {
                self.left = self.total
            }
            self.end = Some(Instant::now() + Duration::from_secs(self.left))
        }
    }
    fn tick(&mut self) -> bool {
        if let Some(end) = self.end {
            self.left = end
                .saturating_duration_since(Instant::now())
                .as_secs_f64()
                .ceil() as u64;
            if self.left == 0 {
                self.end = None;
                return true;
            }
        }
        false
    }
}
fn time(s: u64) -> String {
    format!("{:02}:{:02}", s / 60, s % 60)
}
fn label(t: &str, class: &str) -> gtk::Label {
    let l = gtk::Label::new(Some(t));
    l.style_context().add_class(class);
    l.set_xalign(0.0);
    l.set_ellipsize(gtk::pango::EllipsizeMode::End);
    l.set_max_width_chars(28);
    l
}
fn button(t: &str, f: impl Fn() + 'static) -> gtk::Button {
    let b = gtk::Button::with_label(t);
    b.set_valign(gtk::Align::Center);
    b.connect_clicked(move |_| f());
    b
}
fn meter(parent: &Row, f: impl Fn(f64) + 'static) -> gtk::ProgressBar {
    let b = gtk::ProgressBar::new();
    b.set_hexpand(true);
    b.set_valign(gtk::Align::Center);
    let ev = gtk::EventBox::new();
    ev.add(&b);
    ev.set_size_request(-1, 17);
    ev.set_hexpand(true);
    ev.add_events(gdk::EventMask::BUTTON_MOTION_MASK | gdk::EventMask::BUTTON_RELEASE_MASK);
    let dragging = Rc::new(Cell::new(false));
    let drag = dragging.clone();
    let weak = b.downgrade();
    ev.connect_motion_notify_event(move |e, a| {
        if drag.get() {
            if let Some(bar) = weak.upgrade() {
                bar.set_fraction((a.position().0 / e.allocated_width() as f64).clamp(0., 1.))
            }
        }
        glib::Propagation::Stop
    });
    let drag = dragging.clone();
    ev.connect_button_press_event(move |_, _| {
        drag.set(true);
        glib::Propagation::Stop
    });
    ev.connect_button_release_event(move |e, a| {
        if dragging.replace(false) {
            f((a.position().0 / e.allocated_width() as f64).clamp(0., 1.));
        }
        glib::Propagation::Stop
    });
    parent.add(&ev);
    b
}
fn timer_page(s: Services) -> (Row, impl Fn()) {
    let page = Row::new(H, 20);
    page.set_valign(gtk::Align::Center);
    let ring = gtk::DrawingArea::new();
    ring.set_size_request(125, 125);
    let c = s.timer.clone();
    ring.connect_draw(move |area, ctx| {
        let t = c.borrow();
        let turn = std::f64::consts::TAU;
        ctx.translate(
            area.allocated_width() as f64 / 2.,
            area.allocated_height() as f64 / 2.,
        );
        for i in 0..60 {
            let a = i as f64 * turn / 60.;
            let inner = if i % 5 == 0 { 46. } else { 51. };
            if (i as u64) * t.total < t.left * 60 {
                ctx.set_source_rgb(1., 0.48 + 0.23 * i as f64 / 60., 0.22)
            } else {
                ctx.set_source_rgb(0.21, 0.21, 0.22)
            }
            ctx.set_line_width(2.4);
            ctx.set_line_cap(gtk::cairo::LineCap::Round);
            ctx.move_to(inner * a.sin(), -inner * a.cos());
            ctx.line_to(57. * a.sin(), -57. * a.cos());
            let _ = ctx.stroke();
        }
        ctx.set_source_rgb(1., 0.58, 0.24);
        ctx.set_line_width(3.);
        let a = t.left as f64 * turn / t.total as f64;
        ctx.move_to(0., 0.);
        ctx.line_to(34. * a.sin(), -34. * a.cos());
        let _ = ctx.stroke();
        ctx.arc(0., 0., 4., 0., turn);
        let _ = ctx.fill();
        glib::Propagation::Proceed
    });
    page.add(&ring);
    let content = Row::new(V, 9);
    content.set_hexpand(true);
    content.set_valign(gtk::Align::Center);
    page.add(&content);
    let top = Row::new(H, 7);
    let digits = label("25:00", "digits");
    digits.set_hexpand(true);
    top.add(&digits);
    let timer = s.timer.clone();
    let start = button("Start", move || timer.borrow_mut().toggle());
    class(&start, "start");
    start.set_size_request(90, 40);
    top.add(&start);
    let timer = s.timer.clone();
    top.add(&glyph("", "Reset", move || {
        let mut t = timer.borrow_mut();
        let total = t.total;
        t.reset(total)
    }));
    content.add(&top);
    let presets = Row::new(H, 6);
    presets.set_homogeneous(true);
    let mut choices = vec![];
    for minutes in [5, 15, 25, 45, 60] {
        let timer = s.timer.clone();
        let b = button(&format!("{minutes} min"), move || {
            timer.borrow_mut().reset(minutes * 60)
        });
        presets.add(&b);
        choices.push((minutes, b))
    }
    content.add(&presets);
    let prev = Cell::new(None);
    (page, move || {
        let t = s.timer.borrow();
        if prev.replace(Some((t.left, t.end))) == Some((t.left, t.end)) {
            return;
        }
        ring.queue_draw();
        digits.set_text(&time(t.left));
        presets.set_sensitive(t.end.is_none());
        start.set_label(if t.end.is_some() {
            "Pause"
        } else if t.left < t.total && t.left != 0 {
            "Resume"
        } else {
            "Start"
        });
        for (n, b) in &choices {
            toggle_class(b, "preset", *n * 60 == t.total)
        }
    })
}
fn mask(w: &gtk::Window, open: bool) {
    let width = w.allocated_width();
    let trigger = pref("NOTCH_TRIGGER", 180, 48, width.max(48));
    if let Some(window) = w.window() {
        let region = compact::input_region(
            width,
            w.allocated_height(),
            trigger,
            open,
            workspaces::bar_height(),
        );
        window.input_shape_combine_region(&region, 0, 0);
    }
}

fn reset_home(was_open: &mut bool, open: bool, opacity: f64, enabled: bool) -> bool {
    if open {
        *was_open = true;
    } else if *was_open && opacity == 0. {
        *was_open = false;
        return enabled;
    }
    false
}

#[derive(Default)]
struct ShelfReturn {
    pinned: bool,
    until: Option<Instant>,
}
impl ShelfReturn {
    fn accept(&mut self, changed: bool, now: Instant) -> bool {
        if changed {
            self.pinned = true;
            self.until = Some(now + Duration::from_millis(1500));
        }
        changed
    }
    fn navigate(&mut self, is_shelf: bool) {
        if !is_shelf {
            *self = Self::default();
        }
    }
    fn hold_open(&self, now: Instant) -> bool {
        self.until.is_some_and(|until| now < until)
    }
}

fn add_shelf_items(files: &mut Vec<String>, incoming: impl IntoIterator<Item = String>) -> bool {
    let old_len = files.len();
    for uri in incoming {
        if !files.contains(&uri) {
            files.insert(0, uri)
        }
    }
    old_len != files.len()
}

fn panel(monitor: &gdk::Monitor, s: Services, feed: Option<workspaces::Feed>, open_on_shelf: bool) {
    let w = gtk::Window::new(gtk::WindowType::Toplevel);
    w.set_decorated(false);
    w.set_app_paintable(true);
    w.set_visual(
        gtk::prelude::GtkWindowExt::screen(&w)
            .and_then(|s| s.rgba_visual())
            .as_ref(),
    );
    // GTK owns both objects for the duration of these layer-shell calls.
    unsafe {
        let ptr = w.to_glib_none().0;
        gtk_layer_init_for_window(ptr);
        gtk_layer_set_namespace(ptr, c"boring-notch".as_ptr());
        gtk_layer_set_monitor(ptr, monitor.to_glib_none().0);
        gtk_layer_set_layer(ptr, 3);
        gtk_layer_set_anchor(ptr, 2, 1);
        gtk_layer_set_exclusive_zone(ptr, -1);
    }
    w.connect_draw(|_, ctx| {
        let _ = ctx.save();
        ctx.set_operator(gtk::cairo::Operator::Clear);
        let _ = ctx.paint();
        let _ = ctx.restore();
        glib::Propagation::Proceed
    });
    let (media_window, mut compact_view) = compact::surface(monitor, &s, feed);
    let panel = Row::new(V, 9);
    class(&panel, "panel");
    panel.set_margin_top(workspaces::bar_height());
    panel.set_size_request(pref("NOTCH_WIDTH", 688, 672, 950), 214);
    let stack = gtk::Stack::new();
    let retain = Rc::new(RefCell::new(ShelfReturn {
        pinned: open_on_shelf,
        ..Default::default()
    }));
    let keep = retain.clone();
    stack.connect_visible_child_name_notify(move |stack| {
        keep.borrow_mut()
            .navigate(stack.visible_child_name().as_deref() == Some("Shelf"));
    });
    let (tabs, mut update_header) = header(&stack, s.clone());
    panel.add(&tabs);
    let (media, mut update_media) = player(s.clone());
    let (calendar, mut update_week) = week(&stack, s.clone());
    let home = Row::new(H, 18);
    home.add(&media);
    home.add(&calendar);
    let hover = Rc::new(Cell::new(false));
    let (files, mut update_files) = shelf_page(s.clone(), hover.clone());
    let (clock, update_timer) = timer_page(s.clone());
    let (devices, mut update_devices, cam) = devices();
    stack.add_named(&home, "Media");
    stack.add_named(&files, "Shelf");
    stack.add_named(&clock, "Timer");
    stack.add_named(&agenda(&stack, s.offset.clone()), "Agenda");
    stack.add_named(&reminders(s.reminders.clone()), "Tasks");
    stack.add_named(&devices, "Devices");
    stack.add_named(&settings(s.clone()), "Settings");
    let (edit, mut update_editor) = playback::editor(s.clone());
    stack.add_named(&edit, "Playback");
    stack.set_transition_type(gtk::StackTransitionType::SlideLeftRight);
    stack.set_transition_duration(220);
    let pages = [
        "Media", "Shelf", "Agenda", "Tasks", "Timer", "Playback", "Devices", "Settings",
    ];
    panel.add(&stack);
    panel.set_opacity(0.);
    let weak = stack.downgrade();
    let tint = s.color.clone();
    panel.connect_draw(move |area, c| {
        let t = area.opacity();
        let z = 1. - (1. - t).powi(3);
        let width = area.allocated_width() as f64;
        c.translate(width * 0.36 * (1. - z), 0.);
        c.scale(0.28 + 0.72 * z, 0.06 + 0.94 * z);
        let home = weak
            .upgrade()
            .is_some_and(|v| v.visible_child_name().as_deref() == Some("Media"));
        shape(c, width, area.allocated_height() as f64, home, tint.get());
        glib::Propagation::Proceed
    });
    let weak = panel.downgrade();
    stack.connect_visible_child_name_notify(move |_| {
        if let Some(p) = weak.upgrade() {
            p.queue_draw()
        }
    });
    w.add(&panel);
    let open = Rc::new(Cell::new(false));
    let state = open.clone();
    w.connect_size_allocate(move |win, _| mask(win, state.get()));
    w.add_events(
        gdk::EventMask::ENTER_NOTIFY_MASK
            | gdk::EventMask::LEAVE_NOTIFY_MASK
            | gdk::EventMask::SCROLL_MASK,
    );
    let h = hover.clone();
    w.connect_enter_notify_event(move |_, _| {
        h.set(true);
        glib::Propagation::Proceed
    });
    let h = hover.clone();
    w.connect_leave_notify_event(move |_, e| {
        if e.detail() != gdk::NotifyType::Inferior {
            h.set(false)
        }
        glib::Propagation::Proceed
    });
    let swipe = gtk::GestureSwipe::new(&panel);
    let nav = stack.clone();
    let threshold = pref("NOTCH_SWIPE", 400, 100, 2500) as f64;
    let dismiss = hover.clone();
    let options = s.opts.clone();
    swipe.connect_swipe(move |_, dx, dy| {
        if !options.borrow().iter().any(|x| x == "quiet")
            && dy < -threshold
            && dy.abs() > dx.abs() * 1.5
        {
            dismiss.set(false);
            return;
        }
        if !options.borrow().iter().any(|x| x == "quiet")
            && dx.abs() > threshold
            && dx.abs() > dy.abs() * 1.5
        {
            let current = pages
                .iter()
                .position(|p| Some(*p) == nav.visible_child_name().as_deref())
                .unwrap_or(0);
            let next = if dx < 0. {
                (current + 1) % pages.len()
            } else {
                (current + pages.len() - 1) % pages.len()
            };
            nav.set_visible_child_name(pages[next])
        }
    });
    let o = open.clone();
    let view = stack.clone();
    w.connect_scroll_event(move |_, e| {
        if o.get() && view.visible_child_name().as_deref() == Some("Media") {
            match e.direction() {
                gdk::ScrollDirection::Up => run(
                    "wpctl",
                    &["set-volume", "-l", "1", "@DEFAULT_AUDIO_SINK@", "3%+"],
                ),
                gdk::ScrollDirection::Down => {
                    run("wpctl", &["set-volume", "@DEFAULT_AUDIO_SINK@", "3%-"])
                }
                _ => {}
            }
        }
        glib::Propagation::Proceed
    });
    w.drag_dest_set(gtk::DestDefaults::ALL, &targets(), gdk::DragAction::COPY);
    w.drag_dest_set_track_motion(true);
    let drag_origin = Rc::new(RefCell::new(None));
    let h = hover.clone();
    let view = stack.clone();
    let origin = drag_origin.clone();
    w.connect_drag_motion(move |_, _, _, _, _| {
        h.set(true);
        if view.visible_child_name().as_deref() != Some("Shelf") {
            *origin.borrow_mut() = view.visible_child_name();
            view.set_visible_child_name("Shelf");
        }
        false
    });
    let h = hover.clone();
    let origin = drag_origin.clone();
    let view = stack.clone();
    w.connect_drag_leave(move |_, _, _| {
        h.set(false);
        let (h, origin, view) = (h.clone(), origin.clone(), view.clone());
        // GTK can notify drag-leave just before delivering the dropped data.
        glib::timeout_add_local_once(Duration::from_millis(225), move || {
            if !h.get() {
                if let Some(tab) = origin.take() {
                    if view.visible_child_name().as_deref() == Some("Shelf") {
                        view.set_visible_child_name(&tab);
                    }
                }
            }
        });
    });
    let store = s.files.clone();
    let keep = retain.clone();
    let view = stack.clone();
    w.connect_drag_data_received(move |_, _, _, _, data, id, _| {
        let changed = add_shelf_items(&mut store.borrow_mut(), incoming(data, id));
        if keep.borrow_mut().accept(changed, Instant::now()) {
            drag_origin.take();
            view.set_visible_child_name("Shelf");
        }
    });
    w.show_all();
    if open_on_shelf {
        stack.set_visible_child_name("Shelf");
        retain.borrow_mut().pinned = true;
    } else if let Ok(tab) = std::env::var("NOTCH_TAB") {
        if stack.child_by_name(&tab).is_some() {
            stack.set_visible_child_name(&tab)
        }
    }
    mask(&w, false);
    let normal_delay = pref("NOTCH_DELAY", 125, 0, 1000) as u128;
    let gone = Rc::new(Cell::new(false));
    let removed = gone.clone();
    monitor.connect_invalidate(move |_| removed.set(true));
    let mut since = Instant::now();
    let mut previous = false;
    let mut last = Instant::now();
    let mut alpha: f64 = 0.;
    let mut color = s.color.get();
    let mut wide = false;
    let mut was_open = false;
    glib::timeout_add_local(Duration::from_millis(25), move || {
        if gone.get() {
            if open.get() {
                s.count.fetch_sub(1, Ordering::Relaxed);
            }
            media_window.close();
            w.close();
            return glib::ControlFlow::Break;
        }
        let active = s.media.lock().unwrap().playing;
        let target_open = hover.get() || retain.borrow().hold_open(Instant::now());
        if previous != target_open {
            previous = target_open;
            since = Instant::now()
        }
        let delay = if s.opts.borrow().iter().any(|x| x == "fast") {
            0
        } else {
            normal_delay
        };
        if previous != open.get()
            && since.elapsed().as_millis() >= if previous { delay } else { 275 }
        {
            if !previous {
                cam.hide();
                cam.show()
            }
            open.set(previous);
            mask(&w, previous);
            if previous {
                s.count.fetch_add(1, Ordering::Relaxed);
                s.refresh_media();
                last = Instant::now() - Duration::from_secs(1);
            } else {
                s.count.fetch_sub(1, Ordering::Relaxed);
            }
        }
        let _keep_swipe = &swipe;
        let wide_now = s.opts.borrow().iter().any(|x| x == "wide");
        if wide_now != wide {
            wide = wide_now;
            let width = if wide {
                800
            } else {
                pref("NOTCH_WIDTH", 688, 672, 950)
            };
            panel.set_size_request(width, 214);
            w.resize(width, 214);
        }
        let reduced = s.opts.borrow().iter().any(|x| x == "motion");
        let next = if reduced {
            if open.get() {
                1.
            } else {
                0.
            }
        } else {
            (alpha + if open.get() { 0.09 } else { -0.14 }).clamp(0., 1.)
        };
        if reset_home(
            &mut was_open,
            open.get(),
            next,
            s.opts.borrow().iter().any(|x| x == "home") && !retain.borrow().pinned,
        ) {
            stack.set_transition_duration(0);
            stack.set_visible_child_name("Media")
        }
        compact_view(active, next, reduced);
        if alpha != next {
            alpha = next;
            panel.set_opacity(alpha)
        }
        if open.get() && last.elapsed().as_millis() >= 125 {
            last = Instant::now();
            stack.set_transition_duration(if reduced { 0 } else { 220 });
            if s.color.get() != color {
                color = s.color.get();
                panel.queue_draw()
            }
            update_header();
            if stack.visible_child_name().as_deref() == Some("Playback") {
                update_editor()
            }
            if stack.visible_child_name().as_deref() == Some("Media") {
                update_media();
                update_week();
            }
            update_files();
            update_timer();
            if stack.visible_child_name().as_deref() == Some("Devices") {
                update_devices()
            }
        }
        glib::ControlFlow::Continue
    });
}
fn main() {
    match std::env::args_os()
        .nth(1)
        .as_deref()
        .and_then(std::ffi::OsStr::to_str)
    {
        Some("-V" | "--version") => {
            println!("boring-notch {}", env!("CARGO_PKG_VERSION"));
            return;
        }
        Some("-h" | "--help") => {
            println!(
                "Usage: boring-notch [FILE ...]
\
                Linux Wayland widget. Optional FILE paths start in the shelf.
\
                --check-todoist   Check the configured helper; print only the record count
\
                --version         Print the version and exit"
            );
            return;
        }
        Some("--check-todoist") => {
            let raw = todoist::fetch();
            let Ok(tasks) = serde_json::from_str::<Vec<serde_json::Value>>(&raw) else {
                eprintln!(
                    "No Todoist data. Configure NOTCH_TODOIST_HELPER and check its JSON output."
                );
                std::process::exit(1);
            };
            println!("Todoist helper returned {} records", tasks.len());
            return;
        }
        _ => {}
    }
    // gtk-layer-shell requires a Wayland session with the layer-shell protocol.
    if gtk::init().is_err() || unsafe { gtk_layer_is_supported() } == 0 {
        eprintln!("Boring Notch requires a Wayland compositor with layer-shell support.");
        std::process::exit(1);
    }
    let css = gtk::CssProvider::new();
    css.load_from_data(include_bytes!("style.css")).unwrap();
    gtk::StyleContext::add_provider_for_screen(&gdk::Screen::default().unwrap(), &css, 800);
    let s = Services::default();
    s.keys.set(playback::slots());
    *s.favorites.borrow_mut() = restore("favorites.json");
    s.color.set((235, 148, 167));
    *s.opts.borrow_mut() = restore("options.json");
    *s.reminders.borrow_mut() = restore("reminders.json");
    let tasks = s.reminders.clone();
    glib::timeout_add_local(Duration::from_secs(1), move || {
        let mut v = tasks.borrow_mut();
        let n = v.len();
        let time = now();
        v.retain(|line| {
            let Some((stamp, text)) = line.split_once(' ') else {
                return false;
            };
            if stamp.parse::<i64>().unwrap_or_default() <= time {
                run(
                    "notify-send",
                    &[
                        "-a",
                        "Boring Notch",
                        "--",
                        "Reminder",
                        &glib::markup_escape_text(text),
                    ],
                );
                false
            } else {
                true
            }
        });
        if n != v.len() {
            save("reminders.json", &v)
        }
        glib::ControlFlow::Continue
    });
    if pref("NOTCH_SAVE_SHELF", 0, 0, 1) == 1 {
        s.opts.borrow_mut().push("keep".into())
    }
    {
        let opts = s.opts.clone();
        if opts.borrow().iter().any(|x| x == "keep") {
            *s.files.borrow_mut() = restore("shelf.json")
                .into_iter()
                .filter(|u| {
                    ["file:///", "text:", "https://", "http://"]
                        .iter()
                        .any(|p| u.starts_with(p))
                })
                .collect();
        }
        let files = s.files.clone();
        let mut before = files.borrow().clone();
        glib::timeout_add_local(Duration::from_millis(300), move || {
            let v = files.borrow();
            if opts.borrow().iter().any(|x| x == "keep") && before != *v {
                save("shelf.json", &v);
                before = v.clone()
            }
            glib::ControlFlow::Continue
        });
    }
    let launch_files = std::env::args_os()
        .skip(1)
        .filter_map(|path| std::fs::canonicalize(path).ok())
        .map(|path| gio::File::for_path(path).uri().to_string());
    let open_on_shelf = add_shelf_items(&mut s.files.borrow_mut(), launch_files);
    s.timer.borrow_mut().reset(1500);
    let _media_bus = s.poll();
    track_art(s.clone());
    let timer = s.timer.clone();
    glib::timeout_add_local(Duration::from_millis(200), move || {
        if timer.borrow_mut().tick() {
            run("notify-send", &["-a", "Boring Notch", "Timer complete"])
        }
        glib::ControlFlow::Continue
    });
    let feed = workspaces::Feed::open();
    let display = gdk::Display::default().unwrap();
    for i in 0..display.n_monitors() {
        panel(
            &display.monitor(i).unwrap(),
            s.clone(),
            feed.clone(),
            open_on_shelf,
        )
    }
    display.connect_monitor_added(move |_, m| panel(m, s.clone(), feed.clone(), false));
    gtk::main();
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn repeated_shelf_dismissal_respects_home_and_motion() {
        for enabled in [false, true] {
            let mut was_open = false;
            for reduced in [true, false, true, false] {
                assert!(!reset_home(&mut was_open, true, 1., enabled));
                if !reduced {
                    assert!(!reset_home(&mut was_open, false, 0.2, enabled));
                }
                assert_eq!(reset_home(&mut was_open, false, 0., enabled), enabled);
                assert!(!reset_home(&mut was_open, false, 0., enabled));
            }
        }
    }
    #[test]
    fn only_a_new_shelf_item_holds_and_pins_the_shelf() {
        let now = Instant::now();
        let mut shelf = ShelfReturn::default();
        let mut files = vec!["file:///example/a.txt".into()];
        assert!(!shelf.accept(add_shelf_items(&mut files, []), now));
        assert!(!shelf.accept(
            add_shelf_items(&mut files, ["file:///example/a.txt".into()]),
            now
        ));
        assert!(!shelf.hold_open(now));
        assert!(!shelf.pinned);
        assert!(shelf.accept(
            add_shelf_items(&mut files, ["file:///example/b.txt".into()]),
            now
        ));
        assert_eq!(files.len(), 2);
        assert!(shelf.hold_open(now + Duration::from_secs(1)));
        assert!(!shelf.hold_open(now + Duration::from_secs(2)));
        assert!(shelf.pinned);
        shelf.navigate(true);
        assert!(shelf.pinned);
        shelf.navigate(false);
        assert!(!shelf.pinned);
        assert!(!shelf.hold_open(now));
    }
    #[test]
    fn prefers_playing() {
        let m=parse("browser\x1fPaused\x1ftitle\x1fa\x1f\x1f0\x1f0\nmpd\x1fPlaying\x1ftwo\x1fb\x1f\x1f6000000\x1f180000000","Volume: 0.42 [MUTED]");
        assert_eq!(m.player, "mpd");
        assert_eq!(m.pos, 6.);
        assert_eq!(m.len, 180.);
        assert!(m.mute);
        assert_eq!(m.volume, 0.42);
    }
    #[test]
    fn timer_once() {
        let mut t = Clock::default();
        t.reset(5);
        t.toggle();
        t.toggle();
        assert!(t.end.is_none());
        t.end = Some(Instant::now());
        assert!(t.tick());
        assert!(!t.tick());
    }
    #[test]
    fn no_false_empty() {
        assert_eq!(agenda_text("{}"), "Calendar unavailable");
        assert_eq!(
            agenda_text(r#"{"status":"ok","events":[]}"#),
            "No scheduled events"
        );
    }
    #[test]
    fn agenda() {
        assert_eq!(
            agenda_text(
                r#"{"status":"ok","events":[{"start":"2026-11-14T09:30:00","summary":"Example"}]}"#
            ),
            "09:30    Example"
        )
    }
}
