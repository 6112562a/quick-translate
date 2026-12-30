#![windows_subsystem = "windows"]
mod api;
mod config;
mod desktop;
mod floating;
mod history;
mod ink;
mod readings;
mod settings;
mod study;
mod translate;
mod tray;
use desktop::*;
use gpui::{Window, prelude::*, *};
use gpui_component::{
    Root,
    input::{Input, InputEvent, InputState},
    text::TextView,
};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

fn logo() -> Arc<Image> {
    static APP_ICON: OnceLock<Arc<Image>> = OnceLock::new();
    APP_ICON
        .get_or_init(|| {
            Arc::new(Image::from_bytes(
                ImageFormat::Png,
                include_bytes!("../assets/icon-128.png").to_vec(),
            ))
        })
        .clone()
}

#[derive(Default)]
struct Panel {
    study: study::Study,
    input: Option<Entity<InputState>>,
    tab: Option<floating::Floating>,
    pinned: bool,
    cfg: config::Config,
    settings: Option<WindowHandle<Root>>,
    menu: Option<bool>,
    history: Option<history::View>,
    output: String,
    status: String,
    seq: u64,
    job: Option<api::Job>,
    idle: Option<Task<()>>,
    cache: std::collections::VecDeque<((usize, usize, String), String)>,
}

impl Panel {
    fn tray_action(&mut self, cmd: tray::Command, w: &mut Window, cx: &mut Context<Self>) {
        use tray::Command::*;
        match cmd {
            Restore | Settings => {
                self.idle = None;
                if let Some(t) = &self.tab {
                    t.hide()
                }
                handle(w).restore();
                self.input
                    .as_ref()
                    .unwrap()
                    .update(cx, |i, cx| i.focus(w, cx));
                if matches!(cmd, Settings) {
                    self.open_settings(cx)
                }
            }
            Hide if tray::available() => {
                if let Some(t) = &self.tab {
                    t.hide()
                }
                self.background(w, cx);
                handle(w).show(false);
            }
            Hide => return,
            Dock => self.fold(w, cx),
            Exit => cx.quit(),
        }
        cx.notify()
    }
    fn invalidate(&mut self) {
        self.seq += 1;
        self.job = None;
        self.status.clear();
        self.output.clear();
        self.menu = None;
    }
    fn submit(&mut self, cx: &mut Context<Self>) {
        if self.job.is_some() {
            return;
        }
        self.invalidate();
        if let Err(e) = self.request(cx) {
            self.status = e
        }
        cx.notify()
    }
    fn request(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        let text = self
            .input
            .as_ref()
            .unwrap()
            .read(cx)
            .value()
            .trim()
            .to_owned();
        if text.is_empty() {
            return Err("请先输入原文".into());
        }
        if text.len() > 64 * 1024 {
            return Err("请将长文本分段翻译".into());
        }
        let id = self.cfg.active;
        // Settings changes clear the cache before the new model, address or prompt is used.
        let k = (id, if self.cfg.uses_ai() { self.cfg.mode } else { 0 }, text);
        if let Some((_, v)) = self.cache.iter().find(|(key, _)| key == &k) {
            self.output = v.clone();
            self.status = "缓存".into();
            self.record_history(&k.2);
            return Ok(());
        }
        let secret = match self.cfg.profile(id).secret(id) {
            Ok(v) => v,
            Err(_) if id == 3 => String::new(),
            Err(e) => return Err(e),
        };
        let (job, rx) = api::start(&self.cfg, secret, &k.2)?;
        self.job = Some(job);
        self.status = "等待译文…".into();
        let seq = self.seq;
        cx.spawn(async move |this, cx| {
            while let Ok(event) = rx.recv().await {
                let result = this.update(cx, |p, cx| {
                    if p.seq != seq {
                        return false;
                    }
                    match event {
                        api::Event::Text(s) => {
                            p.status.clear();
                            p.output.push_str(&s)
                        }
                        api::Event::Done => {
                            p.job = None;
                            p.record_history(&k.2);
                            if p.output.len() <= 65536 {
                                if p.cache.len() >= 32 {
                                    p.cache.pop_front();
                                }
                                p.cache.push_back((k.clone(), p.output.clone()));
                            }
                        }
                        api::Event::Error(e) => {
                            p.job = None;
                            p.output.clear();
                            p.status = e;
                        }
                    }
                    cx.notify();
                    p.job.is_some()
                });
                if !matches!(result, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
        Ok(())
    }
    fn record_history(&mut self, source: &str) {
        if self.output.trim().is_empty() {
            return;
        }
        let service = config::NAMES[self.cfg.active];
        let mode = self.cfg.uses_ai().then(|| config::MODES[self.cfg.mode]);
        match history::record(source, &self.output, service, mode) {
            Ok(entries) => {
                if let Some(view) = &mut self.history {
                    view.entries = entries;
                }
            }
            Err(error) => self.status = error,
        }
    }
    fn choose(&mut self, mode: bool, i: usize, w: &mut Window, cx: &mut Context<Self>) {
        self.invalidate();
        if mode {
            self.cfg.mode = i
        } else {
            self.cfg.active = i
        }
        if let Err(e) = self.cfg.save() {
            self.status = e
        }
        self.input
            .as_ref()
            .unwrap()
            .update(cx, |v, cx| v.focus(w, cx));
        cx.notify()
    }
    fn open_settings(&mut self, cx: &mut Context<Self>) {
        self.menu = None;
        let this = cx.weak_entity();
        cx.defer(move |cx| {
            let _ = this.update(cx, |p, cx| {
                if let Some(h) = p.settings {
                    if h.update(cx, |_, w, _| {
                        handle(w).restore();
                        w.activate_window()
                    })
                    .is_ok()
                    {
                        return;
                    }
                }
                p.settings = settings::open(cx.weak_entity(), p.cfg.clone(), p.pinned, cx);
                if p.settings.is_none() {
                    p.status = "无法打开设置".into();
                    cx.notify()
                }
            });
        });
    }
    fn background(&mut self, w: &Window, cx: &mut Context<Self>) {
        self.menu = None;
        if let Some(s) = self.settings {
            let _ = s.update(cx, |_, w, _| handle(w).show(false));
        }
        self.study.close(cx);
        let h = handle(w);
        self.idle = Some(cx.spawn(async move |this, cx| {
            Timer::after(Duration::from_secs(15)).await;
            let _ = this.update(cx, |p, cx| {
                if h.visible()
                    || p.job.is_some()
                    || p.settings.is_some_and(|s| s.is_active(cx) == Some(true))
                {
                    return;
                }
                while p.cache.len() > 8 {
                    p.cache.pop_front();
                }
                p.cache.shrink_to_fit();
                desktop::trim_idle_pages();
            });
        }));
    }
    fn fold(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let h = handle(w);
        if self.tab.is_none() {
            let (sender, receiver) = async_channel::unbounded();
            let Some(tab) = floating::Floating::new(h, w.scale_factor(), sender) else {
                self.status = "无法显示悬浮图标".into();
                cx.notify();
                return;
            };
            self.tab = Some(tab);
            cx.spawn_in(w, async move |this, cx| {
                while let Ok(event) = receiver.recv().await {
                    if this
                        .update_in(cx, |p, w, cx| match event {
                            floating::Event::Open => p.tray_action(tray::Command::Restore, w, cx),
                            floating::Event::Moved(position) => {
                                p.cfg.tab_position = Some(position);
                                if let Err(error) = p.cfg.save() {
                                    p.status = error;
                                    cx.notify();
                                }
                            }
                        })
                        .is_err()
                    {
                        break;
                    }
                }
            })
            .detach();
        }
        self.background(w, cx);
        self.tab.as_ref().unwrap().show(h, self.cfg.tab_position);
        h.show(false);
    }
}
fn action(id: &'static str, title: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .cursor_pointer()
        .px_2()
        .py_1()
        .rounded_md()
        .text_sm()
        .text_color(rgb(0x22635d))
        .hover(|d| d.bg(rgb(0xdcefe9)))
        .child(title)
}
fn translation_html(text: &str) -> String {
    let mut html = String::from("<p>");
    for ch in text.chars() {
        match ch {
            '&' => html.push_str("&amp;"),
            '<' => html.push_str("&lt;"),
            '>' => html.push_str("&gt;"),
            '\r' => {}
            '\n' => html.push_str("<br>"),
            _ => html.push(ch),
        }
    }
    html.push_str("</p>");
    html
}

impl Render for Panel {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let input = self.input.as_ref().unwrap();
        let value = input.read(cx).value();
        let ai = self.cfg.uses_ai();
        let row = if self.cfg.study && self.menu.is_none() && self.history.is_none() {
            self.study
                .row(&value, &self.output, w.viewport_size().width.into(), cx)
        } else {
            None
        };
        let direction = if ai && self.cfg.mode == 4 {
            "英文润色"
        } else if value.trim().is_empty() {
            "中文 ⇄ 英语"
        } else if translate::chinese(&value) {
            "中文 → 英语"
        } else {
            "英语 → 中文"
        };
        let hint = if !self.status.is_empty() {
            self.status.clone()
        } else if self.menu.is_some() && ai {
            self.cfg.profiles[self.cfg.active].model.clone()
        } else if row.is_some() {
            "点击下方汉字查看笔顺，按回车翻译。".into()
        } else if ai {
            format!(
                "{} · {}\n按回车发送原文。首次使用请先配置密钥。",
                config::NAMES[self.cfg.active],
                self.cfg.profiles[self.cfg.active].model
            )
        } else {
            "百度通用文本翻译\n首次使用请在设置中填写 APP ID 和密钥。".into()
        };
        let wide = w.viewport_size().width >= px(640.);

        let submit = action(
            "submit",
            if self.job.is_some() {
                "取消"
            } else {
                "翻译  ↵"
            },
        )
        .px_3()
        .py_2()
        .bg(rgb(0x11695d))
        .text_color(white())
        .hover(|d| d.bg(rgb(0x0c5148)))
        .on_click(cx.listener(|p, _, _, cx| {
            if p.job.is_some() {
                p.invalidate();
                p.status = "已取消".into();
                cx.notify()
            } else {
                p.submit(cx)
            }
        }));
        let header =
            div()
                .flex()
                .items_center()
                .gap_1()
                .pb_2()
                .border_b_1()
                .border_color(rgb(0xe2ebe8))
                .child(
                    div()
                        .flex()
                        .flex_1()
                        .items_center()
                        .gap_2()
                        .py_1()
                        .window_control_area(WindowControlArea::Drag)
                        .child(img(logo()).size(px(24.)))
                        .font_weight(FontWeight::BOLD)
                        .text_base()
                        .child("轻译"),
                )
                .child(
                    action("pin", if self.pinned { "已置顶" } else { "置顶" }).on_click(
                        cx.listener(|p, _, w, cx| {
                            p.pinned = !p.pinned;
                            let h = handle(w);
                            let r = h.rect();
                            h.place(r.left, r.top, p.pinned);
                            cx.notify()
                        }),
                    ),
                )
                .child(action("fold", "贴边").on_click(cx.listener(|p, _, w, cx| p.fold(w, cx))))
                .when(tray::available(), |d| {
                    d.child(action("tray", "托盘").on_click(
                        cx.listener(|p, _, w, cx| p.tray_action(tray::Command::Hide, w, cx)),
                    ))
                })
                .child(div().w(px(1.)).h(px(16.)).bg(rgb(0xd8e4e0)))
                .child(
                    action("quit", "退出")
                        .text_color(rgb(0x637975))
                        .hover(|d| d.bg(rgb(0xfce5db)).text_color(rgb(0x943517)))
                        .on_click(|_, _, cx| cx.quit()),
                );
        let layout = div()
            .size_full()
            .bg(rgb(0xfafcfb))
            .text_color(rgb(0x203f3c))
            .font_family("Microsoft YaHei UI")
            .text_sm()
            .flex()
            .flex_col()
            .p_4()
            .pt_2()
            .gap_2()
            .child(header);
        if let Some(history) = &self.history {
            return layout.child(history.render(w, cx));
        }
        let source = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .when(wide, |d| d.pt_3())
            .gap_2()
            .when(!wide, |d| d.justify_center())
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(div().flex_1().text_color(rgb(0x4d716a)).child(direction))
                    .child(action("clear", "清空").on_click(cx.listener(|p, _, w, cx| {
                        p.input.as_ref().unwrap().update(cx, |i, cx| {
                            i.set_value("", w, cx);
                            i.focus(w, cx)
                        });
                        p.invalidate();
                        cx.notify()
                    })))
                    .child(submit),
            )
            .child(Input::new(input));
        let result = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .p_3()
            .gap_1()
            .bg(rgb(0xeaf5f1))
            .rounded_lg()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(if self.status == "缓存" {
                        "译文 · 缓存"
                    } else {
                        "译文"
                    })
                    .when(!self.output.is_empty(), |d| {
                        d.child(
                            action("copy", "复制全文").on_click(cx.listener(|p, _, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(p.output.clone()));
                            })),
                        )
                    }),
            )
            .when(
                !self.output.is_empty() && !self.status.is_empty() && self.status != "缓存",
                |d| {
                    d.child(
                        div()
                            .text_xs()
                            .text_color(rgb(0x895015))
                            .child(self.status.clone()),
                    )
                },
            )
            .child(div().id("out").flex_1().overflow_y_scroll().when_else(
                self.output.is_empty(),
                |d| d.text_color(rgb(0x52716c)).text_sm().child(hint),
                |d| {
                    d.text_lg().text_color(rgb(0x153e39)).child(
                        TextView::html("translation-text", translation_html(&self.output), w, cx)
                            .selectable(true),
                    )
                },
            ));

        let mut choices = div()
            .flex()
            .flex_wrap()
            .gap_1()
            .bg(rgb(0xeaf5f1))
            .rounded_md()
            .p_1();
        if let Some(mode) = self.menu {
            let items: Vec<_> = if mode {
                config::MODES.iter().copied().enumerate().collect()
            } else {
                config::SERVICES
                    .iter()
                    .map(|&i| (i, config::NAMES[i]))
                    .collect()
            };
            for (i, label) in items {
                choices = choices.child(
                    action(label, label)
                        .when(mode, |d| d.w(relative(0.31)).justify_center())
                        .when(
                            i == if mode { self.cfg.mode } else { self.cfg.active },
                            |d| d.bg(rgb(0xcfe8df)),
                        )
                        .on_click(cx.listener(move |p, _, w, cx| p.choose(mode, i, w, cx))),
                );
            }
        }
        let footer = div()
            .flex()
            .items_center()
            .justify_between()
            .pt_2()
            .border_t_1()
            .border_color(rgb(0xe2ebe8))
            .child(
                action("engine", config::NAMES[self.cfg.active])
                    .child(" ▾")
                    .on_click(cx.listener(|p, _, _, cx| {
                        p.menu = if p.menu == Some(false) {
                            None
                        } else {
                            Some(false)
                        };
                        cx.notify()
                    })),
            )
            .when(ai, |d| {
                d.child(
                    action("mode", config::MODES[self.cfg.mode])
                        .child(" ▾")
                        .on_click(cx.listener(|p, _, _, cx| {
                            p.menu = if p.menu == Some(true) {
                                None
                            } else {
                                Some(true)
                            };
                            cx.notify()
                        })),
                )
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(
                        action("study", "拼音")
                            .when(self.cfg.study, |d| d.bg(rgb(0xd8eee7)))
                            .on_click(cx.listener(|p, _, _, cx| {
                                p.cfg.study = !p.cfg.study;
                                if !p.cfg.study {
                                    p.study.close(cx)
                                }
                                if let Err(e) = p.cfg.save() {
                                    p.status = e
                                }
                                cx.notify()
                            })),
                    )
                    .child(div().w(px(1.)).h(px(16.)).bg(rgb(0xd8e4e0)))
                    .child(
                        action("history", "历史").on_click(cx.listener(|p, _, w, cx| {
                            p.menu = None;
                            p.history = Some(history::View::open());
                            w.blur();
                            cx.notify();
                        })),
                    )
                    .child(
                        action("settings", "设置")
                            .font_weight(FontWeight::SEMIBOLD)
                            .on_click(cx.listener(|p, _, _, cx| p.open_settings(cx))),
                    ),
            );
        layout
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .gap_3()
                    .when(!wide, |d| d.flex_col())
                    .child(source)
                    .child(result),
            )
            .children(row)
            .when(self.menu.is_some(), |d| d.child(choices))
            .child(footer)
    }
}
fn close_to_tray(_: &mut Window, cx: &mut App) -> bool {
    if tray::available() {
        tray::send(tray::Command::Hide);
        false
    } else {
        cx.quit();
        true
    }
}
fn main() {
    Application::new().run(|cx| {
        gpui_component::init(cx);
        gpui_component::Theme::change(gpui_component::ThemeMode::Light, None, cx);
        cx.on_app_quit(|_| {
            tray::uninstall();
            async {}
        })
        .detach();

        cx.open_window(
            WindowOptions {
                titlebar: Some(TitlebarOptions {
                    title: Some("轻译".into()),
                    appears_transparent: true,
                    ..Default::default()
                }),
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(px(458.), px(393.)),
                    cx,
                ))),
                window_min_size: Some(size(px(366.), px(360.))),
                ..Default::default()
            },
            |w, cx| {
                tray::set_icons(handle(w));
                w.on_window_should_close(cx, close_to_tray);
                let input = cx.new(|cx| InputState::new(w, cx).placeholder("输入原文，按回车翻译"));
                input.update(cx, |i, cx| i.focus(w, cx));
                let view = cx.new(|cx| {
                    if let Some(rx) = tray::install(handle(w)) {
                        cx.spawn_in(w, async move |this, cx| {
                            while let Ok(cmd) = rx.recv().await {
                                if this
                                    .update_in(cx, |p: &mut Panel, w, cx| p.tray_action(cmd, w, cx))
                                    .is_err()
                                {
                                    break;
                                }
                            }
                        })
                        .detach();
                    }
                    cx.subscribe_in(
                        &input,
                        w,
                        |p: &mut Panel, _, e: &InputEvent, _, cx| match e {
                            InputEvent::PressEnter { .. } => p.submit(cx),
                            InputEvent::Change => {
                                p.invalidate();
                                cx.notify()
                            }
                            _ => {}
                        },
                    )
                    .detach();
                    let mut p = Panel {
                        input: Some(input),
                        ..Default::default()
                    };
                    match config::Config::load() {
                        Ok(cfg) => p.cfg = cfg,
                        Err(e) => p.status = e,
                    }
                    p
                });
                cx.new(|cx| Root::new(view, w, cx))
            },
        )
        .unwrap();
        cx.activate(true);
    });
}
