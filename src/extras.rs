use super::*;
use std::path::PathBuf;
pub fn blip(file: Option<&str>) {
    let mut cmd = Command::new("systemd-run");
    cmd.args(["--user", "--collect", "--quiet", "--"])
        .arg("blip");
    if let Some(uri) = file {
        let Some(path) = gio::File::for_uri(uri).path() else {
            return;
        };
        if !path.exists() {
            run(
                "notify-send",
                &["Boring Notch", "The original file is unavailable"],
            );
            return;
        }
        cmd.arg("--file").arg(path);
    }
    match cmd.spawn() {
        Ok(mut c) => {
            std::thread::spawn(move || {
                if c.wait().is_ok_and(|s| !s.success()) {
                    run(
                        "notify-send",
                        &["Boring Notch", "Blip could not open this request"],
                    )
                }
            });
        }
        Err(_) => run("notify-send", &["Boring Notch", "Blip is unavailable"]),
    }
}
pub fn waveform(c: &gtk::cairo::Context, color: (u8, u8, u8), phase: Option<f64>) {
    for i in 0..6 {
        let x = i as f64;
        let h = if let Some(t) = phase {
            4. + 13. * (t * 5. + x * 0.77).sin().abs() * (t * 2. - x * 0.3).cos().abs()
        } else {
            3.
        };
        let (r, g, b) = color;
        c.set_source_rgb(r as f64 / 255., g as f64 / 255., b as f64 / 255.);
        c.set_line_width(3.);
        c.set_line_cap(gtk::cairo::LineCap::Round);
        c.move_to(x * 5.5 + 3., 10. - h / 2.);
        c.line_to(x * 5.5 + 3., 10. + h / 2.);
        let _ = c.stroke();
    }
}
pub fn viz(s: Services) -> gtk::DrawingArea {
    let a = gtk::DrawingArea::new();
    a.set_size_request(32, 20);
    let count = s.count.clone();
    let start = Instant::now();
    a.connect_draw(move |_, c| {
        let t = start.elapsed().as_secs_f64();
        let playing =
            s.media.lock().unwrap().playing && !s.opts.borrow().iter().any(|x| x == "motion");
        waveform(c, s.color.get(), playing.then_some(t));
        glib::Propagation::Proceed
    });
    let weak = a.downgrade();
    glib::timeout_add_local(Duration::from_millis(40), move || {
        let Some(a) = weak.upgrade() else {
            return glib::ControlFlow::Break;
        };
        if count.load(Ordering::Relaxed) > 0 && a.is_mapped() {
            a.queue_draw()
        }
        glib::ControlFlow::Continue
    });
    a
}
fn scroll(child: &impl IsA<gtk::Widget>) -> gtk::ScrolledWindow {
    let w = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
    w.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
    w.set_vexpand(true);
    w.add(child);
    w
}
pub fn agenda_text(raw: &str) -> String {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(raw) else {
        return "Calendar unavailable".into();
    };
    if v["status"] != "ok" {
        return "Calendar unavailable".into();
    }
    let Some(events) = v["events"].as_array() else {
        return "Calendar unavailable".into();
    };
    if events.is_empty() {
        return "No scheduled events".into();
    }
    events
        .iter()
        .map(|e| {
            let start = if e["all_day"] == true {
                "All day"
            } else {
                e["start"]
                    .as_str()
                    .and_then(|x| x.get(11..16))
                    .unwrap_or("—")
            };
            format!(
                "{}    {}",
                start,
                e["summary"].as_str().unwrap_or("Untitled")
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}
pub fn agenda(stack: &gtk::Stack, offset_from_home: Rc<Cell<i32>>) -> Row {
    let page = Row::new(V, 7);
    let header = Row::new(H, 6);
    page.add(&header);
    let title = label("Today", "title");
    title.set_hexpand(true);
    header.add(&title);
    let columns = Row::new(H, 16);
    columns.set_homogeneous(true);
    let make = |name: &str| {
        let col = Row::new(V, 5);
        let h = label(name, "section");
        col.add(&h);
        let text = gtk::Label::new(Some("Loading…"));
        text.set_xalign(0.);
        text.set_yalign(0.);
        text.set_line_wrap(true);
        text.set_line_wrap_mode(gtk::pango::WrapMode::WordChar);
        text.set_max_width_chars(29);
        let pane = scroll(&text);
        col.add(&pane);
        columns.add(&col);
        (text, h, pane)
    };
    let first = Row::new(V, 5);
    let heading = label("Todoist", "section");
    first.add(&heading);
    let todo = Row::new(V, 2);
    let left = scroll(&todo);
    first.add(&left);
    columns.add(&first);
    let (cal, cal_title, right) = make("Nextcloud");
    class(&cal_title, "calhead");
    page.add(&columns);
    let day = Rc::new(Cell::new(0i32));
    let version = Rc::new(Cell::new(0));
    let undated = gtk::ToggleButton::with_label("Undated");
    let toggle = undated.downgrade();
    let selected = day.clone();
    let request = Rc::new(move |offset: i32| {
        day.set(if offset == 99 { 0 } else { day.get() + offset });
        let Ok(now) = glib::DateTime::now_local() else {
            return;
        };
        let Ok(date) = now.add_days(day.get()) else {
            return;
        };
        title.set_text(&date.format("%a, %d %b").unwrap());
        let today = now.format("%F").unwrap().to_string();
        let date = date.format("%F").unwrap().to_string();
        let no_date = toggle.upgrade().is_some_and(|b| b.is_active());
        heading.set_text(if no_date {
            "Todoist · undated"
        } else if today == date {
            "Todoist · today and overdue"
        } else {
            "Todoist · due"
        });
        let seq = version.get() + 1;
        version.set(seq);
        let generation = version.clone();
        let tasks = todo.clone();
        let events = cal.clone();
        crate::todoist::display(&tasks, Err("Loading…".into()));
        events.set_text("Loading…");
        left.vadjustment().set_value(0.);
        right.vadjustment().set_value(0.);
        enum Response {
            Tasks(Result<Vec<crate::todoist::Task>, String>),
            Calendar(String),
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let other = tx.clone();
        let query = date.clone();
        std::thread::spawn(move || {
            let raw = crate::todoist::fetch();
            let _ = other.send(Response::Tasks(crate::todoist::tasks(
                &raw, &query, &today, no_date,
            )));
        });
        std::thread::spawn(move || {
            let _ = tx.send(Response::Calendar(read_calendar(&date)));
        });
        glib::timeout_add_local(Duration::from_millis(80), move || {
            if generation.get() != seq {
                return glib::ControlFlow::Break;
            }
            loop {
                match rx.try_recv() {
                    Ok(Response::Tasks(t)) => crate::todoist::display(&tasks, t),
                    Ok(Response::Calendar(t)) => events.set_text(&t),
                    Err(std::sync::mpsc::TryRecvError::Empty) => {
                        return glib::ControlFlow::Continue
                    }
                    Err(_) => return glib::ControlFlow::Break,
                }
            }
        });
    });
    for (text, n) in [("‹", -1), ("Today", 99), ("›", 1), ("Refresh", 0)] {
        let f = request.clone();
        header.add(&button(text, move || f(n)))
    }
    let f = request.clone();
    undated.connect_toggled(move |_| f(0));
    header.add(&undated);

    stack.connect_visible_child_name_notify(move |view| {
        if view.visible_child_name().as_deref() == Some("Agenda") {
            selected.set(offset_from_home.replace(0));
            request(0)
        }
    });
    page
}
pub fn pref(name: &str, default: i32, low: i32, high: i32) -> i32 {
    std::env::var(name)
        .ok()
        .and_then(|s| s.parse::<i32>().ok())
        .unwrap_or(default)
        .clamp(low, high)
}

fn path(name: &str) -> PathBuf {
    glib::user_data_dir().join("boring-notch").join(name)
}
pub fn restore(name: &str) -> Vec<String> {
    std::fs::read(path(name))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}
pub fn save(name: &str, lines: &[String]) {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let p = path(name);
    let tmp = p.with_extension("tmp");
    let result = (|| -> std::io::Result<()> {
        std::fs::create_dir_all(p.parent().unwrap())?;
        let mut out = std::fs::OpenOptions::new()
            .create(true)
            .truncate(true)
            .write(true)
            .mode(0o600)
            .open(&tmp)?;
        out.write_all(&serde_json::to_vec(lines)?)?;
        std::fs::rename(tmp, p)
    })();
    if result.is_err() {
        run(
            "notify-send",
            &["Boring Notch", "Could not save local data"],
        )
    }
}
pub fn now() -> i64 {
    glib::DateTime::now_local().unwrap().to_unix()
}
pub fn reminders(items: Rc<RefCell<Vec<String>>>) -> Row {
    let page = Row::new(V, 6);
    let header = Row::new(H, 5);
    let hint = label("Reminder from clipboard", "title");
    hint.set_hexpand(true);
    header.add(&hint);
    for (text, minutes) in [("5 min", 5), ("30 min", 30), ("1 hour", 60)] {
        let tasks = items.clone();
        header.add(&button(text, move || {
            let text = read(
                "timeout",
                &["1", "wl-paste", "--no-newline", "--type", "text"],
            );
            let text = text.trim().chars().take(300).collect::<String>();
            if text.is_empty() {
                run("notify-send", &["Boring Notch", "Copy reminder text first"]);
                return;
            }
            let mut tasks = tasks.borrow_mut();
            tasks.push(format!("{} {}", now() + minutes * 60, text));
            tasks.sort();
            save("reminders.json", &tasks)
        }))
    }
    page.add(&header);
    let list = Row::new(V, 5);
    page.add(&scroll(&list));
    let mut previous = None;
    let weak = list.downgrade();
    glib::timeout_add_local(Duration::from_millis(250), move || {
        let Some(list) = weak.upgrade() else {
            return glib::ControlFlow::Break;
        };
        let values = items.borrow();
        if previous.as_ref() != Some(&*values) {
            previous = Some(values.clone());
            for c in list.children() {
                list.remove(&c)
            }
            if values.is_empty() {
                let empty = Row::new(V, 3);
                class(&empty, "empty");
                let icon = label("󰂚", "dropicon");
                icon.set_xalign(0.5);
                empty.add(&icon);
                let text = label("Copy some text, then choose when to be reminded.", "soft");
                text.set_max_width_chars(65);
                text.set_xalign(0.5);
                empty.add(&text);
                list.add(&empty)
            }
            for (index, line) in values.iter().enumerate() {
                if let Some((stamp, text)) = line.split_once(' ') {
                    let date = glib::DateTime::from_unix_local(stamp.parse().unwrap_or(0))
                        .unwrap()
                        .format("%a %H:%M")
                        .unwrap();
                    let row = Row::new(H, 8);
                    class(&row, "control");
                    row.add(&label(&date, "section"));
                    let task = label(text, "body");
                    task.set_hexpand(true);
                    task.set_max_width_chars(45);
                    row.add(&task);
                    let store = items.clone();
                    let expected = line.clone();
                    row.add(&button("Done", move || {
                        let mut v = store.borrow_mut();
                        if v.get(index) == Some(&expected) {
                            v.remove(index);
                            save("reminders.json", &v)
                        }
                    }));
                    list.add(&row)
                }
            }
            list.show_all()
        }
        glib::ControlFlow::Continue
    });
    page
}

// Three light trails orbit a folded paper plane. Only redraw a mapped shelf.
pub fn orbit(s: Services) -> gtk::DrawingArea {
    let count = s.count.clone();
    let view = gtk::DrawingArea::new();
    view.set_size_request(190, 85);
    let start = Instant::now();
    view.connect_draw(move |v, c| {
        let t = if s.opts.borrow().iter().any(|x| x == "motion") {
            0.
        } else {
            start.elapsed().as_secs_f64()
        };
        c.translate(v.allocated_width() as f64 / 2., 43.);
        for (k, (r, g, b)) in [(0.38, 0.71, 1.), (0.67, 0.53, 1.), (0.3, 1., 0.86)]
            .into_iter()
            .enumerate()
        {
            let _ = c.save();
            c.rotate(k as f64 * 0.4 - 0.4);
            for j in 0..85 {
                let fade = 1. - j as f64 / 85.;
                let a = t * 1.85 + k as f64 * 2.094 - j as f64 * 0.022;
                let (x, y) = (a.cos() * 63., a.sin() * 24.);
                c.set_source_rgba(r, g, b, fade * fade * 0.9);
                c.arc(x, y, 0.4 + 1.55 * fade, 0., std::f64::consts::TAU);
                let _ = c.fill();
                if j == 0 {
                    for i in 1..6 {
                        c.set_source_rgba(r, g, b, 0.08);
                        c.arc(x, y, 2. + i as f64 * 1.4, 0., std::f64::consts::TAU);
                        let _ = c.fill();
                    }
                }
            }
            let _ = c.restore();
        }
        c.translate(0., (t * 2.7).sin() * 2.8);
        c.rotate((t * 1.6).sin() * 0.09);
        c.move_to(-17., -2.);
        c.line_to(16., -14.);
        c.line_to(6., 16.);
        c.line_to(-2., 5.);
        c.line_to(8., -7.);
        c.line_to(-6., 3.);
        c.close_path();
        c.set_source_rgb(0.84, 0.92, 1.);
        let _ = c.fill();
        c.move_to(-6., 3.);
        c.line_to(8., -7.);
        c.line_to(-2., 5.);
        c.line_to(-6., 10.);
        c.close_path();
        c.set_source_rgb(0.38, 0.63, 1.);
        let _ = c.fill();
        glib::Propagation::Proceed
    });
    let weak = view.downgrade();
    glib::timeout_add_local(Duration::from_millis(24), move || {
        let Some(v) = weak.upgrade() else {
            return glib::ControlFlow::Break;
        };
        if count.load(Ordering::Relaxed) > 0 && v.is_mapped() {
            v.queue_draw()
        }
        glib::ControlFlow::Continue
    });
    view
}

// Only opt in with a locally owned executable. Pass arguments directly,
// never via a shell. Secrets should be handled by the helper, not the widget.
pub fn helper(name: &str, args: &[&str]) -> Result<String, &'static str> {
    use std::os::unix::fs::PermissionsExt;
    let path = PathBuf::from(std::env::var_os(name).ok_or("not configured")?);
    let metadata = path.metadata().map_err(|_| "unavailable")?;
    if !path.is_absolute() || !metadata.is_file() || metadata.permissions().mode() & 0o111 == 0 {
        return Err("use an absolute path to an executable helper");
    }
    let data = output(Command::new("timeout").arg("20").arg(path).args(args));
    if data.is_empty() {
        return Err("unavailable");
    }
    Ok(data)
}

pub fn read_calendar(date: &str) -> String {
    match helper("NOTCH_CALENDAR_HELPER", &[date]) {
        Ok(raw) => agenda_text(&raw),
        Err(e) => format!("Calendar {e}"),
    }
}
