use super::*;
pub fn fetch() -> String {
    helper("NOTCH_TODOIST_HELPER", &[]).unwrap_or_default()
}

fn local_due(task: &serde_json::Value) -> Option<String> {
    let raw = task["due"]["datetime"]
        .as_str()
        .or_else(|| task["due"]["date"].as_str())
        .or_else(|| task["deadline"]["date"].as_str())?;
    if raw.len() == 10 {
        return Some(raw.to_owned());
    }
    let zone = task["due"]["timezone"]
        .as_str()
        .map(|s| glib::TimeZone::new(Some(s)))
        .unwrap_or_else(glib::TimeZone::local);
    let dt = glib::DateTime::from_iso8601(raw, Some(&zone))
        .ok()?
        .to_local()
        .ok()?;
    Some(dt.format("%F %H:%M").ok()?.to_string())
}
pub struct Task {
    pub id: String,
    pub text: String,
    pub when: String,
    pub urgent: bool,
}
pub fn tasks(raw: &str, date: &str, today: &str, undated: bool) -> Result<Vec<Task>, String> {
    let Ok(tasks) = serde_json::from_str::<Vec<serde_json::Value>>(raw) else {
        return Err("Todoist unavailable · try Refresh".into());
    };
    let mut rows = vec![];
    for item in tasks {
        let due = local_due(&item);
        let when = match due.as_deref() {
            None if undated => "Inbox".to_string(),
            Some(s) if !undated && s.get(..10) == Some(date) => {
                s.get(11..).unwrap_or("Today").to_string()
            }
            Some(s) if !undated && date == today && s.get(..10).is_some_and(|d| d < today) => {
                format!("Late {}", s.get(5..10).unwrap_or(""))
            }
            _ => continue,
        };
        let text = item["content"]
            .as_str()
            .unwrap_or("Untitled")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        let priority = item["priority"].as_i64().unwrap_or(1);
        let id = item["id"].as_str().unwrap_or_default().to_owned();
        rows.push((
            due,
            -priority,
            Task {
                id,
                text,
                when,
                urgent: priority == 4,
            },
        ));
    }
    rows.sort_by(|a, b| (&a.0, a.1).cmp(&(&b.0, b.1)));
    Ok(rows.into_iter().map(|r| r.2).collect())
}
pub fn render(raw: &str, date: &str, today: &str, undated: bool) -> String {
    let list = match tasks(raw, date, today, undated) {
        Ok(l) => l,
        Err(e) => return e,
    };
    if list.is_empty() {
        return "No matching tasks returned".into();
    }
    list.iter()
        .map(|t| format!("{}  {}", if t.urgent { "●" } else { "○" }, t.text))
        .collect::<Vec<_>>()
        .join("\n")
}
pub fn display(col: &Row, result: Result<Vec<Task>, String>) {
    for c in col.children() {
        col.remove(&c)
    }
    match result {
        Err(e) => col.add(&label(&e, "soft")),
        Ok(list) if list.is_empty() => col.add(&label("No tasks due", "soft")),
        Ok(list) => {
            for task in list {
                let id = task.id;
                let b = gtk::Button::new();
                class(&b, "task");
                b.set_tooltip_text(Some(&task.text));
                if !id.is_empty() && id.bytes().all(|x| x.is_ascii_alphanumeric()) {
                    b.connect_clicked(move |_| {
                        run(
                            "xdg-open",
                            &[&format!("https://app.todoist.com/app/task/{id}")],
                        )
                    });
                }
                let r = Row::new(H, 6);
                let late = task.when.starts_with("Late ");
                let badge = label(
                    if task.when == "Inbox" {
                        "—"
                    } else {
                        task.when.trim_start_matches("Late ")
                    },
                    if late { "late" } else { "tiny" },
                );
                badge.set_width_chars(6);
                r.add(&badge);
                let title = label(&task.text, "body");
                title.set_hexpand(true);
                r.add(&title);
                if task.urgent {
                    r.add(&label("●", "late"))
                }
                b.add(&r);
                col.add(&b);
            }
        }
    }
    col.show_all();
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dates() {
        let data = r#"[{"content":"past","due":{"date":"2026-01-01"}},{"content":"current","due":{"date":"2026-01-02"}},{"content":"later","due":{"date":"2026-01-03"}},{"content":"no date","due":null}]"#;
        let today = "2026-01-02";
        let r = render(data, today, today, false);
        assert!(
            r.contains("past")
                && r.contains("current")
                && !r.contains("later")
                && !r.contains("no date")
        );
        assert_eq!(render(data, "2026-01-03", today, false), "○  later");
        assert_eq!(render(data, today, today, true), "○  no date");
        assert!(render("", today, today, false).contains("unavailable"));
    }
    #[test]
    fn utc_conversion() {
        let item = serde_json::json!({"due":{"date":"2026-12-25T23:00:00Z"}});
        let d = local_due(&item).unwrap();
        assert_eq!(
            d,
            glib::DateTime::from_unix_local(1798239600)
                .unwrap()
                .format("%F %H:%M")
                .unwrap()
                .as_str()
        );
    }
}
