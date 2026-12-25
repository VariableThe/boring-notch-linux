use super::*;
use gtk::{
    cairo::{self, Context},
    gdk_pixbuf::{Pixbuf, PixbufLoader},
};
use std::f64::consts::{PI, TAU};
pub fn class(w: &impl IsA<gtk::Widget>, name: &str) {
    w.style_context().add_class(name)
}
pub fn toggle_class(w: &impl IsA<gtk::Widget>, name: &str, on: bool) {
    if on {
        class(w, name)
    } else {
        w.style_context().remove_class(name)
    }
}
pub fn glyph(text: &str, tip: &str, f: impl Fn() + 'static) -> gtk::Button {
    let b = button(text, f);
    class(&b, "glyph");
    b.set_tooltip_text(Some(tip));
    b.set_focus_on_click(false);
    b
}
pub fn shape(c: &Context, w: f64, h: f64, home: bool, color: (u8, u8, u8)) {
    // Edge-to-edge top cap, inset body with lower quarter-circle corners.
    let lip = 14.;
    let shoulder = 10.;
    let radius = 26.;
    c.move_to(0., 0.);
    c.line_to(w, 0.);
    c.line_to(w - lip, shoulder);
    c.arc(w - lip - radius, h - radius, radius, 0., PI / 2.);
    c.arc(lip + radius, h - radius, radius, PI / 2., PI);
    c.line_to(lip, shoulder);
    c.close_path();
    c.set_source_rgb(0.008, 0.008, 0.012);
    let _ = c.fill_preserve();
    c.clip();
    if home {
        let g = cairo::RadialGradient::new(96., 132., 6., 96., 132., 165.);
        let (r, gc, b) = color;
        g.add_color_stop_rgba(0., r as f64 / 255., gc as f64 / 255., b as f64 / 255., 0.60);
        g.add_color_stop_rgba(
            0.55,
            r as f64 / 255.,
            gc as f64 / 255.,
            b as f64 / 255.,
            0.13,
        );
        g.add_color_stop_rgba(1., 0.18, 0.08, 0.25, 0.);
        let _ = c.set_source(&g);
        let _ = c.paint();
    }
}
fn rounded(c: &Context, x: f64, y: f64, w: f64, r: f64) {
    for (a, b, t) in [
        (x + w - r, y + r, -PI / 2.),
        (x + w - r, y + w - r, 0.),
        (x + r, y + w - r, PI / 2.),
        (x + r, y + r, PI),
    ] {
        c.arc(a, b, r, t, t + PI / 2.)
    }
    c.close_path()
}
fn fallback(c: &Context, t: f64) {
    let g = cairo::LinearGradient::new(-60., -60., 45., 68.);
    g.add_color_stop_rgb(0., 0.97, 0.65, 0.43);
    g.add_color_stop_rgb(0.36, 0.90, 0.35, 0.51);
    g.add_color_stop_rgb(0.71, 0.40, 0.23, 0.76);
    g.add_color_stop_rgb(1., 0.16, 0.18, 0.45);
    let _ = c.set_source(&g);
    let _ = c.paint();
    let _ = c.save();
    c.rotate(t);
    let grad = cairo::LinearGradient::new(-50., -50., 45., 48.);
    for (n, k) in [
        (0., 0.05),
        (0.25, 0.17),
        (0.42, 0.026),
        (0.61, 0.07),
        (0.78, 0.21),
        (1., 0.04),
    ] {
        grad.add_color_stop_rgb(n, k, k * 0.9, k + 0.045)
    }
    let _ = c.set_source(&grad);
    c.arc(0., 0., 50., 0., TAU);
    let _ = c.fill();
    for j in 0..23 {
        c.set_line_width(0.5);
        c.set_source_rgba(0.86, 0.76, 1., if j % 6 == 0 { 0.24 } else { 0.085 });
        c.arc(0., 0., 20. + j as f64 * 1.28, 0., TAU);
        let _ = c.stroke();
    }
    for i in 0..2 {
        for j in -18..19 {
            let a = i as f64 * PI + 0.4 + j as f64 * 0.018;
            c.set_source_rgba(1., 0.86, 0.95, 0.12 * (1. - (j as f64 / 19.).abs()));
            c.move_to(0., 0.);
            c.arc(0., 0., 49., a, a + 0.019);
            let _ = c.fill();
        }
    }
    c.set_source_rgb(1., 0.57, 0.39);
    c.arc(0., 0., 17., 0., TAU);
    let _ = c.fill();
    c.set_source_rgb(0.96, 0.30, 0.41);
    c.arc(0., 0., 17., 0., PI);
    let _ = c.fill();
    c.set_source_rgb(0.06, 0.04, 0.1);
    c.arc(0., 0., 3., 0., TAU);
    let _ = c.fill();
    let _ = c.restore();
}
fn image_bytes(uri: &str) -> Option<Vec<u8>> {
    if let Ok((p, _)) = glib::filename_from_uri(uri) {
        let m = p.metadata().ok()?;
        return (m.is_file() && m.len() < 10_000_000)
            .then(|| std::fs::read(p).ok())
            .flatten();
    }
    let host = uri.strip_prefix("https://")?.split('/').next()?;
    if ![
        "i.scdn.co",
        "i.ytimg.com",
        "lh3.googleusercontent.com",
        "is1-ssl.mzstatic.com",
        "i1.sndcdn.com",
        "yt3.ggpht.com",
    ]
    .contains(&host)
    {
        return None;
    }
    let result = Command::new("curl")
        .args([
            "--disable",
            "-fs",
            "--proto",
            "=https",
            "--max-filesize",
            "10000000",
            "--max-time",
            "6",
            "--",
            uri,
        ])
        .output()
        .ok()?;
    result.status.success().then_some(result.stdout)
}
pub fn decode(bytes: &[u8], size: i32) -> Option<Pixbuf> {
    let loader = PixbufLoader::new();
    loader.connect_size_prepared(move |img, w, h| {
        let scale = (size as f64 / w.max(h).max(1) as f64).min(1.);
        img.set_size(
            (w as f64 * scale).max(1.) as i32,
            (h as f64 * scale).max(1.) as i32,
        )
    });
    loader.write(bytes).ok()?;
    loader.close().ok()?;
    loader.pixbuf()
}
pub fn paint_cover(c: &Context, art: Option<&Pixbuf>, size: f64, radius: f64, phase: f64) {
    let _ = c.save();
    rounded(c, -size / 2., -size / 2., size, radius);
    c.clip();
    if let Some(p) = art {
        let scale = size / p.width().min(p.height()) as f64;
        c.scale(scale, scale);
        c.set_source_pixbuf(p, -(p.width() as f64) / 2., -(p.height() as f64) / 2.);
        let _ = c.paint();
    } else {
        c.scale(size / 120., size / 120.);
        fallback(c, phase);
    }
    let _ = c.restore();
}

fn tint(p: &Pixbuf) -> Option<(u8, u8, u8)> {
    let small = p.scale_simple(1, 1, gtk::gdk_pixbuf::InterpType::Bilinear)?;
    let bytes = small.read_pixel_bytes();
    let z = bytes.as_ref();
    let peak = *z[..3].iter().max()? as f64;
    let adjust = |v: u8| (75. + 165. * v as f64 / peak.max(1.)) as u8;
    Some((adjust(z[0]), adjust(z[1]), adjust(z[2])))
}

// One asynchronous artwork loader for all monitors and both sizes.
// Keep at most one request in flight and discard late artwork.
pub fn track_art(s: Services) {
    let mut last = String::new();
    let (tx, rx) = std::sync::mpsc::channel::<(String, Option<Vec<u8>>)>();
    let mut busy = false;
    let mut loaded = String::new();
    glib::timeout_add_local(Duration::from_millis(80), move || {
        let m = s.media.lock().unwrap();
        let uri = m.art.clone();
        let needed = m.playing || s.count.load(Ordering::Relaxed) > 0;
        drop(m);
        if last != uri {
            last = uri.clone();
            loaded.clear();
            s.art.replace(None);
            s.color.set((235, 148, 167));
            s.art_revision.set(s.art_revision.get().wrapping_add(1));
        }
        if let Ok((id, bytes)) = rx.try_recv() {
            busy = false;
            if id == uri {
                loaded = id;
                let image = bytes.and_then(|v| decode(&v, 320));
                if let Some(color) = image.as_ref().and_then(tint) {
                    s.color.set(color);
                }
                s.art.replace(image);
                s.art_revision.set(s.art_revision.get().wrapping_add(1));
            }
        }
        if needed && !busy && loaded != uri {
            busy = true;
            let send = tx.clone();
            std::thread::spawn(move || {
                let data = image_bytes(&uri);
                let _ = send.send((uri, data));
            });
        }
        glib::ControlFlow::Continue
    });
}
fn cover(s: Services) -> gtk::EventBox {
    let box_ = gtk::EventBox::new();
    box_.set_tooltip_text(Some("Show player"));
    let a = gtk::DrawingArea::new();
    a.set_size_request(130, 130);
    a.set_valign(gtk::Align::Center);
    box_.add(&a);
    let m = s.media.clone();
    box_.connect_button_press_event(move |_, _| {
        let id = m.lock().unwrap().player.clone();
        if !id.is_empty() {
            run("playerctl", &["-p", &id, "raise"])
        }
        glib::Propagation::Stop
    });
    let img = s.art.clone();
    let start = Instant::now();
    let media = s.media.clone();
    let options = s.opts.clone();
    let mut_badge = Rc::new(RefCell::new((String::new(), None::<Pixbuf>)));
    let badge = mut_badge.clone();
    a.connect_draw(move |area, c| {
        let m = media.lock().unwrap();
        let size = if m.playing { 128. } else { 116. };
        c.translate(65., area.allocated_height() as f64 / 2.);
        let animate = m.playing && !options.borrow().iter().any(|v| v == "motion");
        paint_cover(
            c,
            img.borrow().as_ref(),
            size,
            18.,
            if animate {
                start.elapsed().as_secs_f64() * 0.68
            } else {
                0.
            },
        );
        if let Some(icon) = badge.borrow().1.as_ref() {
            c.set_source_rgba(0., 0., 0., 0.70);
            c.arc(49., 49., 15., 0., TAU);
            let _ = c.fill();
            c.set_source_pixbuf(icon, 36., 36.);
            let _ = c.paint();
        }
        glib::Propagation::Proceed
    });
    let weak = a.downgrade();
    glib::timeout_add_local(Duration::from_millis(40), move || {
        let Some(a) = weak.upgrade() else {
            return glib::ControlFlow::Break;
        };
        if s.count.load(Ordering::Relaxed) == 0 || !a.is_mapped() {
            return glib::ControlFlow::Continue;
        }
        let m = s.media.lock().unwrap().clone();
        if mut_badge.borrow().0 != m.player {
            let name = m.player.split('.').next().unwrap_or("");
            let app = match name {
                "spotify" => "spotify",
                "chromium" => "chromium",
                "firefox" => "firefox",
                "Beeper" => "beepertexts",
                "vlc" => "vlc",
                "mpv" => "mpv",
                _ => "",
            };
            let icon = if app.is_empty() {
                None
            } else {
                gtk::IconTheme::default().and_then(|theme| {
                    theme
                        .load_icon(app, 26, gtk::IconLookupFlags::FORCE_SIZE)
                        .ok()
                        .flatten()
                })
            };
            *mut_badge.borrow_mut() = (m.player, icon);
        }
        a.queue_draw();
        glib::ControlFlow::Continue
    });
    box_
}
pub fn player(s: Services) -> (Row, impl FnMut()) {
    let row = Row::new(H, 14);
    row.set_valign(gtk::Align::Center);
    row.add(&cover(s.clone()));
    let col = Row::new(V, 3);
    col.set_size_request(208, -1);
    col.set_hexpand(true);
    col.set_valign(gtk::Align::Center);
    row.add(&col);
    let title = label("Now Playing", "title");
    marquee(&title, s.clone());
    let artist = label("", "artist");
    marquee(&artist, s.clone());
    let info = Row::new(H, 5);
    title.set_hexpand(true);
    info.add(&title);
    info.add(&viz(s.clone()));
    col.add(&info);
    col.add(&artist);
    let line = label("", "tiny");
    line.set_no_show_all(true);
    marquee(&line, s.clone());
    col.add(&line);
    let mut lyrics = playback::sync_line(s.clone(), line);
    let times = Row::new(H, 7);
    times.set_margin_top(7);
    let elapsed = label("0:00", "tiny");
    let remain = label("0:00", "tiny");
    times.add(&elapsed);
    let m = s.media.clone();
    let seek = meter(&times, move |v| {
        let m = m.lock().unwrap();
        if m.len > 0. {
            run(
                "playerctl",
                &["-p", &m.player, "position", &format!("{}", v * m.len)],
            )
        }
    });
    times.add(&remain);
    col.add(&times);
    let controls = Row::new(H, 3);
    controls.set_margin_top(4);
    controls.set_halign(gtk::Align::Center);
    col.add(&controls);
    let update_buttons = playback::buttons(&controls, s.clone());
    let mut last_color = None;
    let provider = gtk::CssProvider::new();
    artist.style_context().add_provider(&provider, 1000);
    (row, move || {
        let m = s.media.lock().unwrap().clone();
        let id = m.player.split('.').next().unwrap_or_default();
        let title_text = if !m.title.is_empty() {
            &m.title
        } else if id.is_empty() {
            "Not Playing"
        } else {
            id
        };
        if title.text().as_str() != title_text {
            title.set_text(title_text)
        }
        let artist_text = if !m.artist.is_empty() {
            &m.artist
        } else if m.player.is_empty() {
            "Start a track to listen"
        } else if !m.title.is_empty() {
            id
        } else if m.playing {
            "Now playing"
        } else {
            "Playback paused"
        };
        if artist.text().as_str() != artist_text {
            artist.set_text(artist_text)
        }
        let color = s.color.get();
        if last_color != Some(color) {
            let (r, g, b) = color;
            let _ = provider.load_from_data(
                format!("label.artist {{color:rgb({},{},{});}}", r, g, b).as_bytes(),
            );
            last_color = Some(color);
        }
        update_buttons(&m);
        lyrics(&m);
        controls.set_sensitive(!id.is_empty());
        let fmt = |s: f64| format!("{}:{:02}", s as u64 / 60, s as u64 % 60);
        elapsed.set_text(&fmt(m.pos));
        remain.set_text(&if m.len > 0. {
            format!("−{}", fmt((m.len - m.pos).max(0.)))
        } else {
            "–:––".into()
        });
        seek.set_fraction(if m.len > 0. {
            (m.pos / m.len).clamp(0., 1.)
        } else {
            0.
        });
    })
}
pub fn week(stack: &gtk::Stack, s: Services) -> (Row, impl FnMut()) {
    let box_ = Row::new(V, 6);
    box_.set_size_request(216, -1);
    box_.set_valign(gtk::Align::Center);
    class(&box_, "week");
    let strip = Row::new(H, 1);
    strip.set_homogeneous(true);
    box_.add(&strip);
    let selected = Rc::new(Cell::new(0i32));
    let mut buttons = vec![];
    for offset in -2..=4 {
        let day = selected.clone();
        let b = button("", move || day.set(offset));
        class(&b, "day");
        strip.add(&b);
        buttons.push(b)
    }
    let open = stack.downgrade();
    let summary = |style: &str, kind: &str| {
        let b = gtk::Button::new();
        class(&b, "brief");
        let row = Row::new(H, 9);
        let bar = Row::new(H, 0);
        bar.set_size_request(3, 25);
        class(&bar, style);
        row.add(&bar);
        let detail = Row::new(V, 0);
        let l = label(kind, "briefTitle");
        let below = label("", "tiny");
        detail.add(&l);
        detail.add(&below);
        row.add(&detail);
        b.add(&row);
        let view = open.clone();
        let day = selected.clone();
        let relay = s.offset.clone();
        b.connect_clicked(move |_| {
            if let Some(v) = view.upgrade() {
                relay.set(day.get());
                v.set_visible_child_name("Agenda")
            }
        });
        box_.add(&b);
        (l, below)
    };
    let (todo, tm) = summary("red", "Todoist");
    let (calendar, cm) = summary("blue", "Calendar");
    let mut last = None;
    let mut current = String::new();
    let mut generation = 0;
    let (tx, rx) = std::sync::mpsc::channel::<(usize, bool, String)>();
    (box_, move || {
        let Ok(now) = glib::DateTime::now_local() else {
            return;
        };
        let today = now.format("%F").unwrap().to_string();
        let offset = selected.get();
        let date = now
            .add_days(offset)
            .unwrap()
            .format("%F")
            .unwrap()
            .to_string();
        let private = s.opts.borrow().iter().any(|x| x == "private");
        let key = format!("{date}-{private}");
        if key != current || last.is_none_or(|t: Instant| t.elapsed().as_secs() > 120) {
            current = key;
            last = Some(Instant::now());
            generation += 1;
            for (i, b) in buttons.iter().enumerate() {
                let n = i as i32 - 2;
                let d = now.add_days(n).unwrap();
                let day = d.format("%a").unwrap().chars().next().unwrap();
                let l = b.child().unwrap().downcast::<gtk::Label>().unwrap();
                l.set_markup(&format!("<span size='small' foreground='{}'>{}</span>\n<span weight='semibold'>{}</span>",if n==offset{"#ffffff"}else{"#95959c"},day,d.day_of_month()));
                l.set_justify(gtk::Justification::Center);
                toggle_class(b, "chosen", offset == n);
                toggle_class(b, "today", n == 0);
            }
            todo.set_text("Todoist");
            calendar.set_text("Nextcloud");
            if private {
                tm.set_text("Open agenda to view");
                cm.set_text("Open agenda to view");
                return;
            }
            tm.set_text("Checking tasks…");
            cm.set_text("Checking events…");
            let tx1 = tx.clone();
            let query = date.clone();
            std::thread::spawn(move || {
                let raw = todoist::fetch();
                let _ = tx1.send((
                    generation,
                    true,
                    todoist::render(&raw, &query, &today, false),
                ));
            });
            let tx2 = tx.clone();
            std::thread::spawn(move || {
                let _ = tx2.send((generation, false, super::extras::read_calendar(&date)));
            });
        }
        while let Ok((seq, task, text)) = rx.try_recv() {
            if seq != generation || private {
                continue;
            }
            let n = text.lines().count();
            let first = text.lines().next().unwrap_or("");
            if task {
                if first.starts_with("No matching") {
                    todo.set_text("No tasks due");
                    tm.set_text("Todoist")
                } else if first.starts_with("Todoist unavailable") {
                    todo.set_text("Todoist");
                    tm.set_text("Couldn’t refresh")
                } else {
                    todo.set_text(first.trim_start_matches(['○', '●', ' ']));
                    tm.set_text(&format!(
                        "Todoist   ·   {n} task{}",
                        if n == 1 { "" } else { "s" }
                    ))
                }
            } else if let Some((time, title)) = first.split_once("    ") {
                calendar.set_text(title);
                cm.set_text(&format!("{time}   ·   Nextcloud"))
            } else {
                calendar.set_text(if first.contains("unavailable") {
                    "Nextcloud"
                } else {
                    "No events"
                });
                cm.set_text(if first.contains("unavailable") {
                    "Couldn’t refresh"
                } else {
                    "Calendar"
                })
            }
        }
    })
}
pub fn settings(s: Services) -> Row {
    let grid = Row::new(H, 8);
    grid.set_homogeneous(true);
    for group in [
        [
            ("skip", "15-second skips"),
            ("private", "Hide previews"),
            ("motion", "Reduce motion"),
        ],
        [
            ("keep", "Save shelf"),
            ("clean", "Remove after drag"),
            ("quiet", "Disable swipes"),
        ],
        [
            ("wide", "Wider notch"),
            ("fast", "Open instantly"),
            ("home", "Return to Home"),
        ],
    ] {
        let column = Row::new(V, 4);
        for (key, text) in group {
            let row = Row::new(H, 6);
            class(&row, "setting");
            let l = label(text, "body");
            l.set_hexpand(true);
            row.add(&l);
            let sw = gtk::Switch::new();
            sw.set_valign(gtk::Align::Center);
            sw.set_active(s.opts.borrow().iter().any(|x| x == key));
            let opts = s.opts.clone();
            let files = s.files.clone();
            sw.connect_active_notify(move |w| {
                let mut state = opts.borrow_mut();
                state.retain(|x| x != key);
                if w.is_active() {
                    state.push(key.to_string())
                }
                save("options.json", &state);
                if key == "keep" {
                    if w.is_active() {
                        save("shelf.json", &files.borrow())
                    } else {
                        save("shelf.json", &[])
                    }
                }
            });
            let weak = sw.downgrade();
            let shared = s.opts.clone();
            glib::timeout_add_local(Duration::from_millis(500), move || {
                let Some(w) = weak.upgrade() else {
                    return glib::ControlFlow::Break;
                };
                let on = shared.borrow().iter().any(|x| x == key);
                if w.is_active() != on {
                    w.set_active(on)
                }
                glib::ControlFlow::Continue
            });
            row.add(&sw);
            column.add(&row)
        }
        grid.add(&column)
    }
    grid
}
pub fn header(stack: &gtk::Stack, s: Services) -> (Row, impl FnMut()) {
    let row = Row::new(H, 4);
    let cluster = Row::new(H, 1);
    class(&cluster, "cluster");
    row.add(&cluster);
    let right = Row::new(H, 3);
    for (page, ico, tip) in [
        ("Media", "󰋜", "Home"),
        ("Shelf", "󰉋", "Shelf and Blip"),
        ("Agenda", "󰃭", "Agenda"),
        ("Tasks", "󰄬", "Reminders"),
        ("Timer", "󰔛", "Focus timer"),
        ("Playback", "", "Playback controls and player"),
        ("Devices", "", "Devices"),
        ("Settings", "󰒓", "Preferences"),
    ] {
        let weak = stack.downgrade();
        let b = glyph(ico, tip, move || {
            if let Some(v) = weak.upgrade() {
                v.set_visible_child_name(page)
            }
        });
        if page == "Media" {
            class(&b, "active")
        }
        let w = b.downgrade();
        stack.connect_visible_child_name_notify(move |v| {
            if let Some(b) = w.upgrade() {
                toggle_class(
                    &b,
                    "active",
                    v.visible_child_name().as_deref() == Some(page),
                )
            }
        });
        match page {
            "Media" | "Shelf" => cluster.add(&b),
            "Settings" | "Devices" | "Playback" => right.add(&b),
            _ => row.add(&b),
        }
    }
    let center = label("", "soft");
    center.set_width_chars(13);
    center.set_hexpand(true);
    center.set_xalign(0.5);
    row.add(&center);
    let volume = Row::new(H, 5);
    let mute = glyph("", "Mute or unmute", || {
        run("wpctl", &["set-mute", "@DEFAULT_AUDIO_SINK@", "toggle"])
    });
    volume.add(&mute);
    let bar = meter(&volume, |v| {
        run(
            "wpctl",
            &[
                "set-volume",
                "@DEFAULT_AUDIO_SINK@",
                &format!("{}%", (v * 100.) as i32),
            ],
        )
    });
    volume.set_size_request(112, -1);
    volume.set_hexpand(false);
    volume.set_halign(gtk::Align::End);
    volume.set_margin_end(8);
    row.add(&volume);
    row.add(&right);
    let mut last = None;
    let mut hud = None;
    let mut ready = false;
    let mut files = 0;
    let mut power = String::new();
    let mut measured = Instant::now() - Duration::from_secs(16);
    (row, move || {
        let m = s.media.lock().unwrap();
        let level = (m.volume * 100.).round() as i32;
        if last != Some((level, m.mute)) {
            if ready {
                hud = Some(Instant::now())
            }
            last = Some((level, m.mute));
            ready = m.volume > 0. || m.mute || ready;
            bar.set_fraction(if m.mute { 0. } else { m.volume.clamp(0., 1.) });
            mute.set_label(if m.mute { "󰖁" } else { "" });
        }
        if measured.elapsed().as_secs() > 15 {
            power = battery();
            let active = downloads();
            if active > 0 {
                power = format!("↓   {} partial", active)
            }
            measured = Instant::now()
        }
        let t = s.timer.borrow();
        let count = s.files.borrow().len();
        if files != count {
            files = count;
            toggle_class(&cluster, "occupied", files > 0)
        }
        center.set_text(&if hud.is_some_and(|t| t.elapsed().as_millis() < 1300) {
            if m.mute {
                "Muted".into()
            } else {
                format!("Volume  {level}%")
            }
        } else if t.end.is_some() {
            format!("◷  {}", time(t.left))
        } else {
            power.clone()
        })
    })
}

#[link(name = "pangocairo-1.0")]
extern "C" {
    fn pango_cairo_show_layout(
        ctx: *mut cairo::ffi::cairo_t,
        layout: *mut gtk::pango::ffi::PangoLayout,
    );
}
fn marquee(label: &gtk::Label, s: Services) {
    let origin = Rc::new(Cell::new(Instant::now()));
    let start = origin.clone();
    label.connect_label_notify(move |_| start.set(Instant::now()));
    let options = s.opts.clone();
    let scrolling = Rc::new(Cell::new(false));
    let busy = scrolling.clone();
    let epoch = origin.clone();
    label.connect_draw(move |widget, c| {
        let layout = widget.create_pango_layout(Some(&widget.text()));
        let (width, height) = layout.pixel_size();
        let room = widget.allocated_width();
        let overflow = width - room;
        busy.set(overflow > 0 && !options.borrow().iter().any(|x| x == "motion"));
        if !busy.get() {
            return glib::Propagation::Proceed;
        }
        let travel = overflow as f64 / 32.;
        let phase = epoch.get().elapsed().as_secs_f64() % (travel + 3.5);
        let shift = ((phase - 1.8) / travel).clamp(0., 1.) * overflow as f64;
        let ink = widget.style_context().color(gtk::StateFlags::NORMAL);
        c.rectangle(0., 0., room as f64, widget.allocated_height() as f64);
        c.clip();
        c.set_source_rgba(ink.red(), ink.green(), ink.blue(), 1.);
        c.move_to(-shift, ((widget.allocated_height() - height) / 2) as f64);
        // The GTK drawing context and layout stay alive throughout the synchronous call.
        unsafe { pango_cairo_show_layout(c.to_raw_none(), layout.to_glib_none().0) };
        glib::Propagation::Stop
    });
    let weak = label.downgrade();
    glib::timeout_add_local(Duration::from_millis(25), move || {
        let Some(l) = weak.upgrade() else {
            return glib::ControlFlow::Break;
        };
        if s.count.load(Ordering::Relaxed) == 0 {
            origin.set(Instant::now())
        } else if scrolling.get() && l.is_mapped() {
            l.queue_draw()
        }
        glib::ControlFlow::Continue
    });
}
