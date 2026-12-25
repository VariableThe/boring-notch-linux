use super::*;
use std::{fs, io::Read, path::Path, process::Child};
fn value(p: &Path, key: &str) -> String {
    fs::read_to_string(p.join(key))
        .unwrap_or_default()
        .trim()
        .into()
}
pub fn battery() -> String {
    for d in fs::read_dir("/sys/class/power_supply")
        .into_iter()
        .flatten()
        .flatten()
    {
        let p = d.path();
        let level = value(&p, "capacity");
        if !level.is_empty() {
            return format!(
                "{}  {}%",
                if value(&p, "status") == "Charging" {
                    "Charging"
                } else {
                    "Battery"
                },
                level
            );
        }
    }
    String::new()
}
pub fn downloads() -> usize {
    let dir = glib::user_special_dir(glib::UserDirectory::Downloads)
        .unwrap_or_else(|| glib::home_dir().join("Downloads"));
    fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|d| {
            d.path()
                .extension()
                .is_some_and(|e| e == "part" || e == "crdownload" || e == "download")
        })
        .count()
}
fn camera() -> gtk::Button {
    let b = gtk::Button::new();
    class(&b, "mirror");
    b.set_size_request(192, 124);
    let views = gtk::Stack::new();
    views.set_transition_type(gtk::StackTransitionType::Crossfade);
    let idle = Row::new(V, 5);
    idle.set_valign(gtk::Align::Center);
    let icon = label("", "dropicon");
    icon.set_xalign(0.5);
    idle.add(&icon);
    let hint = label("Start mirror", "body");
    hint.set_xalign(0.5);
    idle.add(&hint);
    let note = label("Camera off", "soft");
    note.set_xalign(0.5);
    idle.add(&note);
    let img = gtk::Image::new();
    views.add_named(&idle, "idle");
    views.add_named(&img, "live");
    b.add(&views);
    let child = Rc::new(RefCell::new(None::<Child>));
    let stop = Rc::new(move |state: &RefCell<Option<Child>>| {
        if let Some(mut c) = state.borrow_mut().take() {
            let _ = c.kill();
            let _ = c.wait();
        }
        views.set_visible_child_name("idle");
        img.clear();
    });
    let state = child.clone();
    let shutdown = stop.clone();
    b.connect_unmap(move |_| shutdown(&state));
    let views = b.child().unwrap().downcast::<gtk::Stack>().unwrap();
    let img = views
        .child_by_name("live")
        .unwrap()
        .downcast::<gtk::Image>()
        .unwrap();
    let generation = Rc::new(Cell::new(0));
    b.connect_clicked(move |_| {
        generation.set(generation.get() + 1);
        if child.borrow().is_some() {
            stop(&child);
            note.set_text("Camera off");
            return;
        }
        if !Path::new("/dev/video0").exists() {
            note.set_text("No camera connected");
            return;
        }
        let Ok(mut process) = Command::new("ffmpeg")
            .args([
                "-nostdin",
                "-loglevel",
                "error",
                "-f",
                "v4l2",
                "-i",
                "/dev/video0",
                "-an",
                "-vf",
                "fps=20,hflip,scale=184:116:force_original_aspect_ratio=increase,crop=184:116",
                "-pix_fmt",
                "rgb24",
                "-f",
                "rawvideo",
                "pipe:1",
            ])
            .stdout(Stdio::piped())
            .spawn()
        else {
            note.set_text("FFmpeg unavailable");
            return;
        };
        let mut stream = process.stdout.take().unwrap();
        *child.borrow_mut() = Some(process);
        note.set_text("Starting camera…");
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        std::thread::spawn(move || loop {
            let mut data = vec![0u8; 184 * 116 * 3];
            if stream.read_exact(&mut data).is_err() || tx.send(data).is_err() {
                break;
            }
        });
        let (state, stack, pic, stop, version, n) = (
            child.clone(),
            views.clone(),
            img.clone(),
            stop.clone(),
            generation.clone(),
            note.clone(),
        );
        let id = version.get();
        glib::timeout_add_local(Duration::from_millis(40), move || {
            if state.borrow().is_none() || id != version.get() {
                return glib::ControlFlow::Break;
            }
            match rx.try_recv() {
                Ok(data) => {
                    let p = gtk::gdk_pixbuf::Pixbuf::from_bytes(
                        &glib::Bytes::from_owned(data),
                        gtk::gdk_pixbuf::Colorspace::Rgb,
                        false,
                        8,
                        184,
                        116,
                        552,
                    );
                    pic.set_from_pixbuf(Some(&p));
                    stack.set_visible_child_name("live");
                    n.set_text("Camera off")
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    stop(&state);
                    n.set_text("Camera unavailable");
                    return glib::ControlFlow::Break;
                }
                _ => {}
            }
            glib::ControlFlow::Continue
        });
    });
    b
}
pub fn devices() -> (Row, impl FnMut(), gtk::Button) {
    let root = Row::new(H, 14);
    let cam = camera();
    root.add(&cam);
    let page = Row::new(V, 5);
    let pane = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
    pane.set_hexpand(true);
    pane.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
    pane.add(&page);
    root.add(&pane);
    let line = |ico: &str, title: &str, tip: &str| {
        let row = Row::new(H, 8);
        class(&row, "control");
        let icon = label(ico, "devicon");
        row.add(&icon);
        let head = label(title, "body");
        head.set_hexpand(true);
        row.add(&head);
        let value = label(tip, "soft");
        row.add(&value);
        page.add(&row);
        (row, value)
    };
    let (audio, mic) = line("", "Microphone", "");
    audio.add(&glyph("󰍭", "Toggle microphone mute", || {
        run("wpctl", &["set-mute", "@DEFAULT_AUDIO_SOURCE@", "toggle"])
    }));
    let (bt, devices) = line("", "Bluetooth", "");
    bt.add(&glyph("", "Bluetooth settings", || {
        run("blueman-manager", &[])
    }));
    let (share, files) = line("󰇚", "Downloads", "");
    share.add(&glyph("󰉋", "Open Downloads", || {
        if let Some(dir) = glib::user_special_dir(glib::UserDirectory::Downloads) {
            run("xdg-open", &[dir.to_str().unwrap_or("")])
        }
    }));
    let mut lights = vec![];
    for dir in ["/sys/class/backlight", "/sys/class/leds"] {
        for d in fs::read_dir(dir).into_iter().flatten().flatten() {
            let id = d.file_name().to_string_lossy().to_string();
            let key = dir.ends_with("leds");
            if key && !id.contains("kbd_backlight") {
                continue;
            }
            let (r, amount) = line("󰃠", if key { "Keyboard" } else { "Brightness" }, "");
            for (icon, step) in [("−", "5%-"), ("+", "+5%")] {
                let name = id.clone();
                r.add(&glyph(icon, "Adjust level", move || {
                    run("brightnessctl", &["-d", &name, "set", step])
                }))
            }
            lights.push((d.path(), amount));
        }
    }
    let (tx, rx) = std::sync::mpsc::channel();
    let mut stamp = Instant::now() - Duration::from_secs(4);
    (
        root,
        move || {
            if let Ok((m, b, n)) = rx.try_recv() {
                let (m, b, n): (String, String, usize) = (m, b, n);
                mic.set_text(&m);
                devices.set_text(&b);
                files.set_text(&if n == 0 {
                    "No active transfers".into()
                } else {
                    format!("{n} partial")
                })
            }
            for (p, l) in &lights {
                let max = value(p, "max_brightness")
                    .parse::<f64>()
                    .unwrap_or(1.)
                    .max(1.);
                let v = value(p, "brightness").parse::<f64>().unwrap_or_default();
                l.set_text(&format!("{:.0}%", 100. * v / max))
            }
            if stamp.elapsed().as_millis() < 1500 {
                return;
            }
            stamp = Instant::now();
            let send = tx.clone();
            std::thread::spawn(move || {
                let m = read("wpctl", &["get-volume", "@DEFAULT_AUDIO_SOURCE@"]);
                let status = if m.contains("MUTED") {
                    "Muted"
                } else if m.is_empty() {
                    "Unavailable"
                } else {
                    "Unmuted"
                };
                let raw = read("timeout", &["1", "bluetoothctl", "devices", "Connected"]);
                let name = raw
                    .lines()
                    .find_map(|l| l.splitn(3, ' ').nth(2))
                    .unwrap_or("No connected devices");
                let _ = send.send((status.to_owned(), name.to_owned(), downloads()));
            });
        },
        cam,
    )
}
