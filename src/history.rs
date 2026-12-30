use crate::config::Config;
use serde::{Deserialize, Serialize};
use std::{fs, io::Read};
use windows_sys::Win32::{Foundation::SYSTEMTIME, System::SystemInformation::GetLocalTime};

pub const MAX_ENTRIES: usize = 100;
const MAX_BYTES: usize = 2 * 1024 * 1024;

#[derive(Clone, Serialize, Deserialize)]
pub struct Entry {
    pub source: String,
    pub output: String,
    pub service: String,
    pub mode: Option<String>,
    pub time: String,
}

pub fn load() -> Result<Vec<Entry>, String> {
    let path = Config::data_path("history.json")?;
    let file = match fs::File::open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(_) => return Err("无法读取翻译历史".into()),
    };
    let mut bytes = Vec::new();
    file.take((MAX_BYTES + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|_| "无法读取翻译历史")?;
    if bytes.len() > MAX_BYTES {
        return Err("翻译历史文件超出大小上限，可清空后重新记录".into());
    }
    let mut entries: Vec<Entry> =
        serde_json::from_slice(&bytes).map_err(|_| "翻译历史文件无法解析，可清空后重新记录")?;
    entries.truncate(MAX_ENTRIES);
    Ok(entries)
}

fn update(f: impl FnOnce() -> Result<Vec<Entry>, String>) -> Result<Vec<Entry>, String> {
    let path = Config::data_path("history.json")?;
    fs::create_dir_all(path.parent().unwrap()).map_err(|_| "无法创建翻译历史目录")?;
    let lock = fs::File::options()
        .write(true)
        .create(true)
        .truncate(false)
        .open(path.with_extension("lock"))
        .map_err(|_| "无法打开翻译历史锁")?;
    lock.lock().map_err(|_| "无法锁定翻译历史")?;
    let mut entries = f()?;
    let bytes = encode(&mut entries)?;
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    fs::write(&tmp, bytes).map_err(|_| "无法写入翻译历史")?;
    if fs::rename(&tmp, path).is_err() {
        let _ = fs::remove_file(tmp);
        return Err("无法更新翻译历史".into());
    }
    Ok(entries)
}

fn encode(entries: &mut Vec<Entry>) -> Result<Vec<u8>, String> {
    entries.truncate(MAX_ENTRIES);
    let mut bytes = vec![b'['];
    let mut kept = 0;
    for entry in entries.iter() {
        let item = serde_json::to_vec(entry).map_err(|_| "无法生成翻译历史")?;
        let separator = usize::from(kept != 0);
        if bytes.len() + separator + item.len() + 1 > MAX_BYTES {
            if kept == 0 {
                return Err("本次译文过长，未保存到历史".into());
            }
            break;
        }
        if kept != 0 {
            bytes.push(b',');
        }
        bytes.extend(item);
        kept += 1;
    }
    bytes.push(b']');
    entries.truncate(kept);
    Ok(bytes)
}

pub fn record(
    source: &str,
    output: &str,
    service: &str,
    mode: Option<&str>,
) -> Result<Vec<Entry>, String> {
    update(|| {
        let mut entries = load()?;
        entries.retain(|entry| {
            entry.source != source
                || entry.output != output
                || entry.service != service
                || entry.mode.as_deref() != mode
        });
        let mut now = SYSTEMTIME::default();
        unsafe { GetLocalTime(&mut now) };
        entries.insert(
            0,
            Entry {
                source: source.into(),
                output: output.into(),
                service: service.into(),
                mode: mode.map(str::to_owned),
                time: format!(
                    "{:04}-{:02}-{:02} {:02}:{:02}",
                    now.wYear, now.wMonth, now.wDay, now.wHour, now.wMinute
                ),
            },
        );
        Ok(entries)
    })
}

pub fn clear() -> Result<Vec<Entry>, String> {
    update(|| Ok(Vec::new()))
}

use crate::{Panel, action, translation_html};
use gpui::{App, ClipboardItem, Context, Div, FontWeight, Window, div, prelude::*, rgb};
use gpui_component::text::TextView;

pub struct View {
    pub entries: Vec<Entry>,
    detail: Option<Entry>,
    confirm_clear: bool,
    message: String,
}

impl View {
    pub fn open() -> Self {
        let (entries, message) = match load() {
            Ok(entries) => (entries, String::new()),
            Err(error) => (Vec::new(), error),
        };
        Self {
            entries,
            detail: None,
            confirm_clear: false,
            message,
        }
    }

    pub fn render(&self, w: &mut Window, cx: &mut Context<Panel>) -> Div {
        let header = div()
            .flex()
            .items_center()
            .justify_between()
            .gap_1()
            .child(div().font_weight(FontWeight::BOLD).child("翻译历史"))
            .child(
                action(
                    "history-back",
                    if self.detail.is_some() {
                        "返回列表"
                    } else {
                        "返回翻译"
                    },
                )
                .on_click(cx.listener(|p, _, w, cx| {
                    if p.history
                        .as_mut()
                        .is_some_and(|view| view.detail.take().is_some())
                    {
                        cx.notify();
                    } else {
                        p.history = None;
                        p.input
                            .as_ref()
                            .unwrap()
                            .update(cx, |input, cx| input.focus(w, cx));
                        cx.notify();
                    }
                })),
            );

        let body = if let Some(entry) = &self.detail {
            div()
                .id("history-detail")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .child(
                    div()
                        .text_xs()
                        .text_color(rgb(0x506c68))
                        .child(metadata(entry)),
                )
                .child(history_text("source", "原文", &entry.source, w, cx))
                .child(history_text("output", "译文", &entry.output, w, cx))
                .into_any_element()
        } else {
            let mut list = div()
                .id("history-list")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll();
            for (index, entry) in self.entries.iter().enumerate() {
                list = list.child(
                    div()
                        .id(("history-entry", index))
                        .p_2()
                        .rounded_md()
                        .mb_1()
                        .bg(rgb(0xeaf5f1))
                        .cursor_pointer()
                        .hover(|d| d.bg(rgb(0xdcefe9)))
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(0x506c68))
                                .child(metadata(entry)),
                        )
                        .child(
                            div()
                                .font_weight(FontWeight::MEDIUM)
                                .child(preview(&entry.source)),
                        )
                        .child(div().child(preview(&entry.output)))
                        .on_click(cx.listener(move |p, _, _, cx| {
                            if let Some(view) = p.history.as_mut() {
                                view.detail = view.entries.get(index).cloned();
                                view.confirm_clear = false;
                                cx.notify();
                            }
                        })),
                );
            }
            if self.entries.is_empty() && self.message.is_empty() {
                list = list.child(div().py_3().text_color(rgb(0x506c68)).child("暂无翻译记录"));
            }
            list.into_any_element()
        };

        let controls = div()
            .flex()
            .items_center()
            .justify_between()
            .gap_1()
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(0x506c68))
                    .child(format!("{} / {MAX_ENTRIES} 条", self.entries.len())),
            )
            .when(!self.entries.is_empty() || !self.message.is_empty(), |d| {
                d.child(
                    div()
                        .flex()
                        .gap_1()
                        .when(self.confirm_clear, |d| {
                            d.child(action("cancel-clear", "取消").on_click(cx.listener(
                                |p, _, _, cx| {
                                    if let Some(view) = p.history.as_mut() {
                                        view.confirm_clear = false;
                                        cx.notify();
                                    }
                                },
                            )))
                        })
                        .child(
                            action(
                                "clear-history",
                                if self.confirm_clear {
                                    "确认清空"
                                } else {
                                    "清空历史"
                                },
                            )
                            .on_click(cx.listener(|p, _, _, cx| {
                                if let Some(view) = p.history.as_mut() {
                                    if view.confirm_clear {
                                        match clear() {
                                            Ok(entries) => {
                                                view.entries = entries;
                                                view.message.clear();
                                            }
                                            Err(error) => view.message = error,
                                        }
                                        view.confirm_clear = false;
                                    } else {
                                        view.confirm_clear = true;
                                    }
                                    cx.notify();
                                }
                            })),
                        ),
                )
            });

        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap_2()
            .child(header)
            .child(body)
            .when(!self.message.is_empty(), |d| {
                d.child(div().text_sm().child(self.message.clone()))
            })
            .when(self.detail.is_none(), |d| d.child(controls))
    }
}

fn metadata(entry: &Entry) -> String {
    let mut label = format!("{} · {}", entry.time, entry.service);
    if let Some(mode) = &entry.mode {
        label.push_str(" · ");
        label.push_str(mode);
    }
    label
}

fn preview(text: &str) -> String {
    let mut chars = text.chars();
    let mut line: String = chars
        .by_ref()
        .take(100)
        .map(|ch| if ch.is_whitespace() { ' ' } else { ch })
        .collect();
    if chars.next().is_some() {
        line.push('…');
    }
    line
}

fn history_text(
    id: &'static str,
    title: &'static str,
    text: &str,
    w: &mut Window,
    cx: &mut App,
) -> Div {
    let clipboard = text.to_owned();
    div()
        .p_2()
        .mb_2()
        .rounded_md()
        .bg(rgb(0xeaf5f1))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(title)
                .child(action(id, "复制").on_click(move |_, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(clipboard.clone()));
                })),
        )
        .child(TextView::html(id, translation_html(text), w, cx).selectable(true))
}

#[test]
fn limits_keep_newest_records() {
    let entry = Entry {
        source: "Hello".into(),
        output: "你好".into(),
        service: "DeepSeek".into(),
        mode: None,
        time: String::new(),
    };
    let mut brief = vec![entry.clone(); MAX_ENTRIES + 1];
    brief[0].source = "Newest".into();
    assert!(encode(&mut brief).unwrap().len() < MAX_BYTES);
    assert_eq!(brief.len(), MAX_ENTRIES);
    assert_eq!(brief[0].source, "Newest");
    let long = Entry {
        output: "译".repeat(32_000),
        ..entry
    };
    let mut large = vec![long; 30];
    assert!(encode(&mut large).unwrap().len() <= MAX_BYTES);
    assert!(!large.is_empty() && large.len() < 30);
}
