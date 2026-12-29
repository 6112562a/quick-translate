#![windows_subsystem = "windows"]
mod api;
mod config;
mod desktop;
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

struct Tab {
    panel: Handle,
}
impl Render for Tab {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .justify_center()
            .items_center()
            .bg(rgb(0xfafcfb))
            .cursor_pointer()
            .hover(|d| d.bg(rgb(0xcdece1)))
            .child(img(logo()).size(px(44.)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, w, cx| {
                    let tab = handle(w);
                    let panel = this.panel;
                    let r = tab.rect();
                    let (x, y) = cursor();
                    cx.spawn(async move |_, _| {
                        let mut moved = false;
                        while held() {
                            let (a, b) = cursor();
                            moved |= (x - a).abs() + (y - b).abs() > 4;
                            if moved {
                                tab.place(r.left + a - x, r.top + b - y, true);
                            }
                            Timer::after(Duration::from_millis(12)).await;
                        }
                        if moved {
                            tab.dock(tab)
                        } else {
                            panel.restore();
                            tab.show(false);
                        }
                    })
                    .detach();
                }),
            )
    }
}

#[derive(Default)]
struct Panel {
    study: study::Study,
    input: Option<Entity<InputState>>,
    tab: Option<Handle>,
    pinned: bool,
    cfg: config::Config,
    settings: Option<WindowHandle<Root>>,
    menu: Option<bool>,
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
                if let Some(t) = self.tab {
                    t.show(false)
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
                if let Some(t) = self.tab {
                    t.show(false)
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
        if id == config::LOCAL {
            self.output =
                translate::local(&text).ok_or("本地未收录，试试 Hello 或切换 AI 服务。")?;
            return Ok(());
        }
        // Settings changes clear the cache before the new model, address or prompt is used.
        let k = (id, self.cfg.mode, text);
        if let Some((_, v)) = self.cache.iter().find(|(key, _)| key == &k) {
            self.output = v.clone();
            self.status = "缓存".into();
            return Ok(());
        }
        let secret = match self.cfg.profiles[id].secret(id) {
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
        self.background(w, cx);
        let h = handle(w);
        if let Some(t) = self.tab {
            t.dock(t);
            t.show(true);
            h.show(false);
            return;
        }
        let scale = w.scale_factor();
        cx.defer_in(w, move |p, _, cx| {
            let mut tab = None;
            let bounds = Bounds::centered(None, size(px(52.), px(52.)), cx);
            let opened = cx.open_window(
                WindowOptions {
                    titlebar: None,
                    kind: WindowKind::PopUp,
                    focus: false,
                    show: false,
                    is_resizable: false,
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    ..Default::default()
                },
                |w, cx| {
                    tab = Some(handle(w));
                    tray::set_icons(handle(w));
                    w.on_window_should_close(cx, close_to_tray);
                    cx.new(|_| Tab { panel: h })
                },
            );
            if let (Ok(_), Some(t)) = (opened, tab) {
                p.tab = Some(t);
                t.size_tab(scale);
                t.dock(h);
                t.show(true);
                h.show(false);
            }
        });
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
impl Render for Panel {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let input = self.input.as_ref().unwrap();
        let value = input.read(cx).value();
        let local = self.cfg.active == config::LOCAL;
        let row = if self.cfg.study && self.menu.is_none() {
            self.study
                .row(&value, &self.output, w.viewport_size().width.into(), cx)
        } else {
            None
        };
        let direction = if !local && self.cfg.mode == 4 {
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
        } else if self.menu.is_some() && !local {
            self.cfg.profiles[self.cfg.active].model.clone()
        } else if row.is_some() {
            "点击下方汉字查看笔顺，按回车翻译。".into()
        } else if !local {
            format!(
                "{} · {}\n按回车发送原文。首次使用请先配置密钥。",
                config::NAMES[self.cfg.active],
                self.cfg.profiles[self.cfg.active].model
            )
        } else {
            "试试「你好」或「Good morning」".into()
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
                        d.child(action("copy", "复制").on_click(cx.listener(|p, _, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(p.output.clone()));
                        })))
                    }),
            )
            .child(div().id("out").flex_1().overflow_y_scroll().when_else(
                self.output.is_empty(),
                |d| d.text_color(rgb(0x52716c)).text_sm().child(hint),
                |d| {
                    d.text_lg()
                        .text_color(rgb(0x153e39))
                        .child(self.output.clone())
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
            let labels: &[&str] = if mode { &config::MODES } else { &config::NAMES };
            for (i, &label) in labels.iter().enumerate() {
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
            .when(!local, |d| {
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
                        action("settings", "设置")
                            .font_weight(FontWeight::SEMIBOLD)
                            .on_click(cx.listener(|p, _, _, cx| p.open_settings(cx))),
                    ),
            );
        div()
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
            .child(header)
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
