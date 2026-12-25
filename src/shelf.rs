use super::*;

pub fn targets() -> [gtk::TargetEntry; 3] {
    [
        gtk::TargetEntry::new("text/uri-list", gtk::TargetFlags::empty(), 0),
        gtk::TargetEntry::new("UTF8_STRING", gtk::TargetFlags::empty(), 1),
        gtk::TargetEntry::new("text/plain", gtk::TargetFlags::empty(), 1),
    ]
}
pub fn incoming(data: &gtk::SelectionData, kind: u32) -> Vec<String> {
    if kind == 0 {
        return data
            .uris()
            .into_iter()
            .map(|x| x.to_string())
            .filter(|x| x.starts_with("file:///") || is_web(x))
            .collect();
    }
    let Some(t) = data.text() else { return vec![] };
    if t.trim().is_empty() {
        return vec![];
    }
    if is_web(&t) {
        vec![t.trim().to_owned()]
    } else {
        vec![format!(
            "text:{}",
            t.chars().take(16000).collect::<String>()
        )]
    }
}
fn is_web(u: &str) -> bool {
    u.starts_with("https://") || u.starts_with("http://")
}
fn copy(text: &str) {
    let v = text.to_owned();
    std::thread::spawn(move || {
        use std::io::Write;
        if let Ok(mut c) = Command::new("wl-copy").stdin(Stdio::piped()).spawn() {
            if let Some(mut f) = c.stdin.take() {
                let _ = f.write_all(v.as_bytes());
            }
            let _ = c.wait();
        }
    });
}
fn preview(uri: &str) -> Option<Vec<u8>> {
    let p = gio::File::for_uri(uri).path()?;
    let ext = p.extension()?.to_str()?.to_ascii_lowercase();
    let bytes = match ext.as_str() {
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" => {
            let meta = p.metadata().ok()?;
            if !meta.is_file() || meta.len() > 15000000 {
                return None;
            }
            std::fs::read(p).ok()?
        }
        "pdf" => {
            Command::new("timeout")
                .args(["3", "pdftoppm", "-singlefile", "-scale-to", "250", "-png"])
                .arg(p)
                .output()
                .ok()?
                .stdout
        }
        "mp4" | "mov" | "mkv" | "webm" => {
            Command::new("timeout")
                .args(["3", "ffmpegthumbnailer", "-s", "220", "-o", "-", "-i"])
                .arg(p)
                .output()
                .ok()?
                .stdout
        }
        _ => return None,
    };
    Some(bytes)
}
fn tile(u: &str, services: &Services, grid: &gtk::Stack) -> Row {
    let file = u.starts_with("file:///");
    let text = u.strip_prefix("text:").unwrap_or(u);
    let value = if file {
        gio::File::for_uri(u)
            .path()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string()
    } else {
        text.into()
    };
    let name = if file {
        gio::File::for_uri(u)
            .basename()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string()
    } else {
        text.split_whitespace().collect::<Vec<_>>().join(" ")
    };
    let item = Row::new(V, 3);
    class(&item, "tile");
    item.set_size_request(120, 117);
    let handle = gtk::EventBox::new();
    let body = Row::new(V, 1);
    handle.add(&body);
    handle.set_tooltip_text(Some(&name));
    let art = gtk::Image::from_icon_name(
        Some(if file {
            "text-x-generic-symbolic"
        } else if is_web(u) {
            "web-browser-symbolic"
        } else {
            "edit-paste-symbolic"
        }),
        gtk::IconSize::LargeToolbar,
    );
    art.set_size_request(94, 52);
    art.set_pixel_size(32);
    body.add(&art);
    let name_label = label(&name, "filename");
    name_label.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
    name_label.set_max_width_chars(13);
    name_label.set_xalign(0.5);
    body.add(&name_label);
    let store = services.files.clone();
    let opts = services.opts.clone();
    let uri = u.to_string();
    let types = targets();
    handle.drag_source_set(
        gdk::ModifierType::BUTTON1_MASK,
        if file || is_web(u) {
            &types[..]
        } else {
            &types[1..]
        },
        gdk::DragAction::COPY,
    );
    let v = value.clone();
    handle.connect_drag_data_get(move |_, _, data, id, _| {
        if id == 0 {
            data.set_uris(&[&uri]);
        } else {
            data.set_text(&v);
        }
    });
    let uri = u.to_string();
    handle.connect_drag_end(move |_, ctx| {
        if ctx.selected_action().contains(gdk::DragAction::COPY)
            && opts.borrow().iter().any(|x| x == "clean")
        {
            store.borrow_mut().retain(|f| f != &uri)
        }
    });
    item.add(&handle);
    let controls = Row::new(H, 1);
    controls.set_halign(gtk::Align::Center);
    let uri = u.to_string();
    let action = if file || is_web(u) {
        glyph("󰏌", "Open", move || run("xdg-open", &[&uri]))
    } else {
        glyph("", "Copy text", move || copy(&value))
    };
    controls.add(&action);
    if file {
        let f = u.to_string();
        let share = glyph("", "Share via Blip", move || blip(Some(&f)));
        class(&share, "sky");
        controls.add(&share);
        let f = u.to_string();
        controls.add(&glyph("", "Send via Bluetooth", move || {
            if let Some(p) = gio::File::for_uri(&f).path() {
                run("blueman-sendto", &[p.to_str().unwrap_or("")])
            }
        }));
    } else if is_web(u) {
        let f = u.to_string();
        controls.add(&glyph("", "Copy link", move || copy(&f)))
    }
    let files = services.files.clone();
    let f = u.to_string();
    controls.add(&glyph("", "Remove from shelf", move || {
        files.borrow_mut().retain(|x| x != &f)
    }));
    item.add(&controls);
    let weak = grid.downgrade();
    let id = u.to_string();
    let detail = Row::new(H, 10);
    let large = gtk::Image::new();
    detail.add(&large);
    let desc = gtk::Label::new(Some(&name));
    desc.set_line_wrap(true);
    desc.set_line_wrap_mode(gtk::pango::WrapMode::WordChar);
    desc.set_max_width_chars(27);
    desc.set_lines(5);
    desc.set_ellipsize(gtk::pango::EllipsizeMode::End);
    desc.set_hexpand(true);
    detail.add(&desc);
    let w = grid.downgrade();
    detail.add(&glyph("", "Close preview", move || {
        if let Some(g) = w.upgrade() {
            g.set_visible_child_name("files")
        }
    }));
    grid.add_named(&detail, u);
    handle.connect_button_release_event(move |_, event| {
        if event.button() == 1 {
            if let Some(g) = weak.upgrade() {
                g.set_visible_child_name(&id)
            }
        }
        glib::Propagation::Proceed
    });
    if file {
        let f = u.to_owned();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(preview(&f));
        });
        glib::timeout_add_local(Duration::from_millis(80), move || {
            let data = match rx.try_recv() {
                Ok(data) => data,
                Err(std::sync::mpsc::TryRecvError::Empty) => return glib::ControlFlow::Continue,
                _ => return glib::ControlFlow::Break,
            };
            if let Some(pic) = data.and_then(|bytes| decode(&bytes, 250)) {
                for (img, limit) in [(&art, 50.), (&large, 118.)] {
                    let scale = limit / pic.width().max(pic.height()) as f64;
                    let scaled = pic.scale_simple(
                        (pic.width() as f64 * scale).max(1.) as i32,
                        (pic.height() as f64 * scale).max(1.) as i32,
                        gtk::gdk_pixbuf::InterpType::Bilinear,
                    );
                    img.set_from_pixbuf(scaled.as_ref())
                }
            }
            glib::ControlFlow::Break
        });
    }
    item
}
pub fn shelf_page(s: Services, hover: Rc<Cell<bool>>) -> (Row, impl FnMut()) {
    let root = Row::new(H, 14);
    let launch = gtk::Button::new();
    class(&launch, "launchpad");
    let left = Row::new(V, 1);
    left.add(&orbit(s.clone()));
    let caption = label("Send with Blip", "title");
    caption.set_xalign(0.5);
    left.add(&caption);
    launch.add(&left);
    launch.set_tooltip_text(Some("Drop a file here to choose a recipient in Blip"));
    launch.connect_clicked(|_| blip(None));
    launch.drag_dest_set(
        gtk::DestDefaults::ALL,
        &targets()[..1],
        gdk::DragAction::COPY,
    );
    let over = hover.clone();
    launch.connect_drag_motion(move |_, _, _, _, _| {
        over.set(true);
        false
    });
    launch.connect_drag_leave(move |_, _, _| hover.set(false));
    launch.connect_drag_data_received(move |_, _, _, _, data, _, _| {
        let uris = data.uris();
        if uris.len() == 1 && uris[0].starts_with("file:///") {
            blip(Some(&uris[0]));
            caption.set_text("Opening Blip…")
        } else {
            caption.set_text("Drop one file")
        }
        let l = caption.clone();
        glib::timeout_add_local_once(Duration::from_millis(1550), move || {
            l.set_text("Send with Blip")
        });
    });
    root.add(&launch);
    let grid = gtk::Stack::new();
    grid.set_hexpand(true);
    grid.set_transition_type(gtk::StackTransitionType::Crossfade);
    grid.set_transition_duration(180);
    class(&grid, "dropzone");
    root.add(&grid);
    let scroll = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
    scroll.set_policy(gtk::PolicyType::Automatic, gtk::PolicyType::Never);
    let list = Row::new(H, 7);
    list.set_valign(gtk::Align::Center);
    scroll.add(&list);
    grid.add_named(&scroll, "files");
    let mut last = None;
    (root, move || {
        grid.set_transition_duration(if s.opts.borrow().iter().any(|x| x == "motion") {
            0
        } else {
            180
        });
        let files = s.files.borrow();
        if last.as_ref() == Some(&*files) {
            return;
        }
        last = Some(files.clone());
        grid.set_visible_child_name("files");
        for c in grid.children() {
            if c != scroll.clone().upcast::<gtk::Widget>() {
                grid.remove(&c)
            }
        }
        for c in list.children() {
            list.remove(&c)
        }
        if files.is_empty() {
            let a = Row::new(V, 4);
            a.set_hexpand(true);
            a.set_halign(gtk::Align::Center);
            for (t, style) in [
                ("󰇚", "dropicon"),
                ("Drop files, links or text", "body"),
                ("Drag back out to use them anywhere", "soft"),
            ] {
                let l = label(t, style);
                l.set_max_width_chars(50);
                l.set_xalign(0.5);
                a.add(&l)
            }
            list.add(&a);
        }
        for f in files.iter() {
            list.add(&tile(f, &s, &grid))
        }
        grid.show_all();
    })
}
