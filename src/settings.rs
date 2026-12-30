use super::*;
use config::{BAIDU, Config, NAMES, Profile};

struct Settings {
    owner: WeakEntity<Panel>,
    selected: usize,
    url: Entity<InputState>,
    model: Entity<InputState>,
    key: Entity<InputState>,
    prompt: Entity<InputState>,
    message: String,
    job: Option<api::Job>,
    seq: u64,
}
impl Settings {
    fn reset(&mut self) {
        self.job = None;
        self.seq += 1;
        self.message.clear();
    }
    fn select(&mut self, id: usize, w: &mut Window, cx: &mut Context<Self>) {
        if self.selected == id {
            return;
        }
        self.reset();
        self.selected = id;
        let cfg = &self.owner.upgrade().unwrap().read(cx).cfg.clone();
        let profile = cfg.profile(id);
        self.url
            .update(cx, |i, cx| i.set_value(profile.url.clone(), w, cx));
        self.model
            .update(cx, |i, cx| i.set_value(profile.model.clone(), w, cx));
        self.key.update(cx, |i, cx| i.set_value("", w, cx));
        cx.notify();
    }
    fn apply(&mut self, test: bool, cx: &mut Context<Self>) -> Result<(), String> {
        let id = self.selected;
        let mut cfg = self
            .owner
            .upgrade()
            .ok_or("主窗口已关闭")?
            .read(cx)
            .cfg
            .clone();
        let get = |i: &Entity<InputState>| i.read(cx).value().trim().to_owned();
        let profile = Profile {
            url: get(&self.url),
            model: get(&self.model),
        };
        if id == BAIDU {
            cfg.baidu_app_id = profile.baidu_app_id()?.to_owned();
        } else {
            profile.endpoint()?;
            cfg.profiles[id] = profile.clone();
        }
        let typed = get(&self.key);
        let key = if typed.is_empty() {
            match profile.secret(id) {
                Ok(k) => k,
                Err(_) if id == 3 => String::new(),
                Err(e) => return Err(e),
            }
        } else {
            typed.clone()
        };
        cfg.active = id;
        if id != BAIDU {
            cfg.prompt = get(&self.prompt);
        }
        if test {
            cfg.mode = 0;
            let (task, rx) = api::start(&cfg, key, "Hello")?;
            self.job = Some(task);
            self.message = "正在测试…".into();
            let seq = self.seq;
            cx.spawn(async move |this, cx| {
                while let Ok(event) = rx.recv().await {
                    let text = match event {
                        api::Event::Text(_) => continue,
                        api::Event::Done => "连接成功，已收到译文。请保存以启用。".into(),
                        api::Event::Error(e) => e,
                    };
                    let _ = this.update(cx, |s, cx| {
                        if s.seq == seq {
                            s.message = text;
                            s.job = None;
                            cx.notify()
                        }
                    });
                    break;
                }
            })
            .detach();
        } else {
            if !typed.is_empty() {
                profile.store(id, &typed)?
            }
            cfg.save()?;
            self.owner
                .update(cx, |p, cx| {
                    p.invalidate();
                    p.cfg = cfg;
                    p.cache.clear();
                    p.status = "配置已保存，按回车翻译".into();
                    cx.notify()
                })
                .map_err(|_| "主窗口已关闭")?;
        }
        Ok(())
    }
}
impl Render for Settings {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut tabs = div().flex().gap_1();
        for (i, tab) in [
            (0, "ds"),
            (1, "ali"),
            (2, "oa"),
            (3, "other"),
            (BAIDU, "baidu"),
        ] {
            tabs = tabs.child(
                action(tab, NAMES[i])
                    .when(self.selected == i, |d| {
                        d.bg(rgb(0xd7efe7)).font_weight(FontWeight::BOLD)
                    })
                    .on_click(cx.listener(move |s, _, w, cx| s.select(i, w, cx))),
            );
        }
        let field = |label: &'static str, i: &Entity<InputState>| {
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(label)
                .child(Input::new(i))
        };
        div()
            .size_full()
            .bg(rgb(0xfafcfb))
            .text_color(rgb(0x203f3c))
            .font_family("Microsoft YaHei UI")
            .text_sm()
            .flex()
            .flex_col()
            .p_5()
            .gap_3()
            .child(
                div()
                    .font_weight(FontWeight::BOLD)
                    .text_lg()
                    .child("翻译服务"),
            )
            .child(tabs)
            .when(self.selected == BAIDU, |d| {
                d.child(field("百度通用文本翻译 APP ID", &self.url))
                    .child(field("百度翻译密钥 · 保存在 Windows 凭据管理器", &self.key))
                    .child(
                        div().text_xs().text_color(rgb(0x506c68)).child(
                            "请先在百度翻译开放平台开通通用文本翻译。免费额度以账户套餐为准。",
                        ),
                    )
            })
            .when(self.selected != BAIDU, |d| {
                d.child(field("API 地址 · 仅填写可信服务", &self.url))
                    .child(field("模型名称", &self.model))
                    .child(field("API Key · 保存在 Windows 凭据管理器", &self.key))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child("自定义翻译提示词 · 各服务共用")
                            .child(Input::new(&self.prompt).h(px(76.))),
                    )
            })
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(0x506c68))
                    .child("切换服务前请先保存。测试将向所填地址发送 Hello，可能产生少量费用。"),
            )
            .child(
                div()
                    .flex_1()
                    .text_color(rgb(0x18675c))
                    .child(self.message.clone()),
            )
            .child(
                div()
                    .flex()
                    .justify_between()
                    .child(
                        action(
                            "test",
                            if self.job.is_some() {
                                "取消测试"
                            } else {
                                "测试连接"
                            },
                        )
                        .on_click(cx.listener(|s, _, _, cx| {
                            let running = s.job.is_some();
                            s.reset();
                            if !running {
                                if let Err(e) = s.apply(true, cx) {
                                    s.message = e
                                }
                            }
                            cx.notify()
                        })),
                    )
                    .child(
                        action("save", "保存并使用")
                            .bg(rgb(0x11695d))
                            .text_color(white())
                            .px_4()
                            .py_2()
                            .hover(|d| d.bg(rgb(0x0c5148)))
                            .on_click(cx.listener(|s, _, w, cx| {
                                s.reset();
                                match s.apply(false, cx) {
                                    Ok(()) => w.remove_window(),
                                    Err(e) => {
                                        s.message = e;
                                        cx.notify()
                                    }
                                }
                            })),
                    ),
            )
    }
}
pub fn open(
    owner: WeakEntity<Panel>,
    cfg: Config,
    pinned: bool,
    cx: &mut App,
) -> Option<WindowHandle<Root>> {
    let id = cfg.active;
    let profile = cfg.profile(id);
    cx.open_window(
        WindowOptions {
            titlebar: Some(TitlebarOptions {
                title: Some("轻译 · 设置".into()),
                ..Default::default()
            }),
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                None,
                size(px(478.), px(590.)),
                cx,
            ))),
            window_min_size: Some(size(px(445.), px(565.))),
            ..Default::default()
        },
        |w, cx| {
            tray::set_icons(handle(w));
            if pinned {
                let h = handle(w);
                let r = h.rect();
                h.place(r.left, r.top, true)
            }
            let field = |v: String,
                         placeholder: &'static str,
                         secret: bool,
                         w: &mut Window,
                         cx: &mut App| {
                cx.new(|cx| {
                    InputState::new(w, cx)
                        .default_value(v)
                        .placeholder(placeholder)
                        .masked(secret)
                })
            };
            let url = field(profile.url.clone(), "输入地址或百度 APP ID", false, w, cx);
            let model = field(profile.model.clone(), "模型 ID", false, w, cx);
            let key = field(String::new(), "留空沿用已保存的密钥", true, w, cx);
            let prompt = cx.new(|cx| {
                InputState::new(w, cx)
                    .multi_line(true)
                    .rows(3)
                    .default_value(cfg.prompt.clone())
            });
            let view = cx.new(|cx| {
                for field in [&url, &model, &key, &prompt] {
                    cx.subscribe(field, |s: &mut Settings, _, event: &InputEvent, cx| {
                        if matches!(event, InputEvent::Change) {
                            s.reset();
                            cx.notify()
                        }
                    })
                    .detach();
                }
                Settings {
                    owner,
                    selected: id,
                    url,
                    model,
                    key,
                    prompt,
                    message: String::new(),
                    job: None,
                    seq: 0,
                }
            });
            cx.new(|cx| Root::new(view, w, cx))
        },
    )
    .ok()
}
