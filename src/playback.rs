use super::*;
const KEYS: [(&str, &str, &str); 10] = [
    ("󰒟", "shuffle", "Shuffle"),
    ("", "previous", "Previous"),
    ("", "play-pause", "Play / pause"),
    ("", "next", "Next"),
    ("󰑖", "loop", "Repeat"),
    ("↶", "back", "Back 15 s"),
    ("↷", "forward", "Ahead 15 s"),
    ("♡", "favorite", "Favorite"),
    ("", "volume", "App volume"),
    ("·", "none", "Empty"),
];
pub fn slots() -> [usize; 5] {
    let mut ids = [0, 1, 2, 3, 4];
    for (i, id) in restore("playback.json").iter().take(5).enumerate() {
        if let Some(j) = KEYS.iter().position(|key| key.1 == id) {
            ids[i] = j
        }
    }
    ids
}
fn favorite(m: &Media) -> String {
    format!("{} — {}", m.artist, m.title)
}
fn action(s: &Services, index: usize) {
    let m = s.media.lock().unwrap().clone();
    let id = m.player.clone();
    if id.is_empty() {
        return;
    }
    let key = if s.opts.borrow().iter().any(|x| x == "skip") && index == 0 {
        "back"
    } else if s.opts.borrow().iter().any(|x| x == "skip") && index == 4 {
        "forward"
    } else {
        KEYS[s.keys.get()[index]].1
    };
    match key {
        "shuffle" => run("playerctl", &["-p", &id, "shuffle", "Toggle"]),
        "loop" => {
            std::thread::spawn(move || {
                let state = read("playerctl", &["-p", &id, "loop"]);
                run(
                    "playerctl",
                    &[
                        "-p",
                        &id,
                        "loop",
                        match state.as_str() {
                            "Playlist" => "Track",
                            "Track" => "None",
                            _ => "Playlist",
                        },
                    ],
                )
            });
        }
        "back" | "forward" => run(
            "playerctl",
            &[
                "-p",
                &id,
                "position",
                if key == "back" { "15-" } else { "15+" },
            ],
        ),
        "favorite" => {
            if !m.title.is_empty() {
                let mut items = s.favorites.borrow_mut();
                let value = favorite(&m);
                if items.contains(&value) {
                    items.retain(|x| x != &value)
                } else {
                    items.push(value)
                }
                save("favorites.json", &items)
            }
        }
        "volume" => {
            std::thread::spawn(move || {
                let v = read("playerctl", &["-p", &id, "volume"]);
                if let Ok(n) = v.parse::<f64>() {
                    run(
                        "playerctl",
                        &[
                            "-p",
                            &id,
                            "volume",
                            &format!("{:.2}", if n >= 0.999 { 0. } else { n + 0.1 }),
                        ],
                    )
                }
            });
        }
        "none" => {}
        _ => run("playerctl", &["-p", &id, key]),
    }
}
pub fn buttons(row: &Row, s: Services) -> impl Fn(&Media) {
    let mut buttons = vec![];
    for i in 0..5 {
        let state = s.clone();
        let b = glyph("", "", move || action(&state, i));
        class(&b, "transport");
        row.add(&b);
        buttons.push(b)
    }
    move |m| {
        let mut keys = s.keys.get();
        if s.opts.borrow().iter().any(|v| v == "skip") {
            keys[0] = 5;
            keys[4] = 6
        }
        for (i, b) in buttons.iter().enumerate() {
            let (mut icon, action, name) = KEYS[keys[i]];
            if action == "play-pause" && m.playing {
                icon = ""
            }
            let liked = action == "favorite" && s.favorites.borrow().contains(&favorite(m));
            if liked {
                icon = "♥"
            }
            toggle_class(b, "liked", liked);
            toggle_class(b, "play", action == "play-pause");
            toggle_class(b, "mode", keys[i] == 0 || keys[i] >= 4);
            if b.label().as_deref() != Some(icon) {
                b.set_label(icon);
                b.set_tooltip_text(Some(if action == "volume" {
                    "Cycle player volume in 10% steps"
                } else {
                    name
                }))
            }
            b.set_visible(action != "none")
        }
    }
}
pub fn editor(s: Services) -> (Row, impl FnMut()) {
    let page = Row::new(V, 7);
    let line = Row::new(H, 6);
    let head = label("Playback controls", "title");
    head.set_hexpand(true);
    line.add(&head);
    let src = s.source.clone();
    let players = s.players.clone();
    let wake = s.clone();
    let choose = button("Auto", move || {
        let list = players.lock().unwrap();
        let mut selected = src.lock().unwrap();
        let next = list
            .iter()
            .position(|p| *p == *selected)
            .map(|i| i + 1)
            .unwrap_or(0);
        *selected = list.get(next).cloned().unwrap_or_default();
        wake.refresh_media();
    });
    choose.set_tooltip_text(Some("Cycle through active media players"));
    line.add(&choose);
    let state = s.clone();
    line.add(&button("Reset", move || {
        state.keys.set([0, 1, 2, 3, 4]);
        save("playback.json", &[]);
        *state.source.lock().unwrap() = String::new();
        state.refresh_media();
    }));
    page.add(&line);
    let group = Row::new(H, 5);
    group.set_homogeneous(true);
    let mut buttons = vec![];
    for i in 0..5 {
        let keys = s.keys.clone();
        let b = button("", move || {
            let mut ids = keys.get();
            ids[i] = (ids[i] + 1) % KEYS.len();
            keys.set(ids);
            save("playback.json", &ids.map(|id| KEYS[id].1.into()))
        });
        class(&b, "slot");
        group.add(&b);
        buttons.push(b)
    }
    page.add(&group);
    let help = label(
        "Click a slot to change its action. Favorites are saved locally.",
        "soft",
    );
    help.set_max_width_chars(90);
    page.add(&help);
    (page, move || {
        let selected = s.source.lock().unwrap().clone();
        choose.set_label(&if selected.is_empty() {
            "Player  ·  Auto".into()
        } else {
            format!(
                "Player  ·  {}",
                selected
                    .split('.')
                    .next()
                    .unwrap_or("")
                    .chars()
                    .take(16)
                    .collect::<String>()
            )
        });
        for (i, b) in buttons.iter().enumerate() {
            let (icon, _, name) = KEYS[s.keys.get()[i]];
            let label = b.child().unwrap().downcast::<gtk::Label>().unwrap();
            label.set_justify(gtk::Justification::Center);
            label.set_markup(&format!(
                "<span font_family='JetBrainsMono Nerd Font' size='large'>{}</span>\n{}",
                icon, name
            ));
        }
    })
}
pub fn lrc(text: &str) -> Vec<(u64, String)> {
    let mut lines = vec![];
    for line in text.lines() {
        let mut rest = line.trim_start_matches('\u{feff}');
        let mut times = vec![];
        while let Some((tag, next)) = rest.strip_prefix('[').and_then(|x| x.split_once(']')) {
            rest = next;
            if let Some((m, s)) = tag.split_once(':') {
                if let (Ok(m), Ok(s)) = (m.parse::<u32>(), s.parse::<f64>()) {
                    if (0.0..60.).contains(&s) {
                        times.push(m as u64 * 60000 + (s * 1000.).round() as u64)
                    }
                }
            }
        }
        for t in times {
            lines.push((t, rest.trim().to_owned()))
        }
    }
    lines.sort_by_key(|p| p.0);
    lines
}
pub fn sync_line(s: Services, l: gtk::Label) -> impl FnMut(&Media) {
    let mut last = String::new();
    let mut lines = vec![];
    move |m| {
        let uri = s
            .files
            .borrow()
            .iter()
            .find(|u| u.starts_with("file:///") && u.to_lowercase().ends_with(".lrc"))
            .cloned()
            .unwrap_or_default();
        if uri != last {
            last = uri.clone();
            lines = gio::File::for_uri(&uri)
                .path()
                .filter(|p| p.metadata().is_ok_and(|m| m.is_file() && m.len() < 1000000))
                .and_then(|p| std::fs::read_to_string(p).ok())
                .map(|t| lrc(&t))
                .unwrap_or_default();
        }
        l.set_visible(!lines.is_empty());
        if !lines.is_empty() {
            let idx = lines.partition_point(|p| p.0 <= (m.pos * 1000.) as u64);
            l.set_text(if idx == 0 { "♪" } else { &lines[idx - 1].1 })
        }
    }
}
#[test]
fn multiple_stamps() {
    let v = lrc("[00:01.2][01:02.42]Example");
    assert_eq!(v[0].0, 1200);
    assert_eq!(v[1].0, 62420)
}
