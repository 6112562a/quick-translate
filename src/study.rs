use super::*;
use crate::{
    ink::{self, Drawing},
    readings::{self, Reading},
};
use std::time::Instant;

#[derive(Default)]
pub struct Study {
    text: String,
    items: Vec<Reading>,
    first: usize,
    detail: Option<WindowHandle<Lesson>>,
    target: bool,
}
impl Study {
    pub fn close(&mut self, cx: &mut Context<Panel>) {
        if let Some(h) = self.detail.take() {
            let _ = h.update(cx, |_, w, _| w.remove_window());
        }
        self.items = Vec::new();
        self.text = String::new();
        self.first = 0;
    }
    fn select(&mut self, idx: usize, pin: bool, anchor: Handle, cx: &mut Context<Panel>) {
        let Some(&item) = self.items.get(idx) else {
            return;
        };
        let owner = cx.weak_entity();
        if let Some(h) = self.detail {
            if h.update(cx, |s, w, cx| {
                *s = Lesson::new(item, idx, owner.clone());
                w.activate_window();
                cx.notify()
            })
            .is_ok()
            {
                return;
            }
        }
        let bounds = Bounds::centered(None, size(px(472.), px(592.)), cx);
        self.detail = cx
            .open_window(
                WindowOptions {
                    titlebar: Some(TitlebarOptions {
                        title: Some("轻译 · 汉字笔顺".into()),
                        ..Default::default()
                    }),
                    window_min_size: Some(size(px(448.), px(510.))),
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    ..Default::default()
                },
                |w, cx| {
                    tray::set_icons(handle(w));
                    handle(w).beside(anchor, pin);
                    cx.new(|_| Lesson::new(item, idx, owner))
                },
            )
            .ok();
    }
    pub fn row(
        &mut self,
        source: &str,
        output: &str,
        width: f32,
        cx: &mut Context<Panel>,
    ) -> Option<Div> {
        let has_src = source.chars().any(readings::is_han);
        let has_dst = output.chars().any(readings::is_han);
        let use_dst = !has_src || (has_dst && self.target);
        let text = if use_dst { output } else { source };
        if self.text != text {
            self.items = readings::annotate(text);
            self.text = text.to_owned();
            self.first = 0;
        }
        if self.items.is_empty() {
            return None;
        }
        let both = has_src && has_dst;
        let available = width - 32. - if both { 60. } else { 0. };
        let pages = self.items.len() as f32 * 54. > available;
        let page = (((available - if pages { 60. } else { 0. }) / 54.).floor() as usize).max(1);
        let start = if pages {
            self.first.min(self.items.len() - 1)
        } else {
            0
        };
        let end = (start + page).min(self.items.len());
        let mut row = div()
            .flex()
            .items_center()
            .justify_center()
            .flex_shrink_0()
            .h(px(58.))
            .rounded_lg()
            .bg(rgb(0xf0f5f3));
        if both {
            row = row.child(
                action("side", if use_dst { "译 ⇄" } else { "原 ⇄" }).on_click(cx.listener(
                    |p, _, _, cx| {
                        p.study.target = !p.study.target;
                        cx.notify()
                    },
                )),
            )
        }
        if pages {
            row = row.child(action("prev-page", "‹").text_xl().on_click(cx.listener(
                move |p, _, _, cx| {
                    p.study.first = if start == 0 {
                        (p.study.items.len().saturating_sub(1) / page) * page
                    } else {
                        start.saturating_sub(page)
                    };
                    cx.notify()
                },
            )))
        }
        for i in start..end {
            let r = self.items[i];
            row = row.child(
                div()
                    .id(("han", i))
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .w(px(54.))
                    .h(px(54.))
                    .rounded_md()
                    .cursor_pointer()
                    .hover(|d| d.bg(rgb(0xd7ece5)))
                    .child(
                        div()
                            .text_size(px(14.))
                            .text_color(rgb(0x11695d))
                            .child(r.sound),
                    )
                    .child(
                        div()
                            .text_size(px(21.))
                            .line_height(px(27.))
                            .child(r.ch.to_string()),
                    )
                    .on_click(
                        cx.listener(move |p, _, w, cx| p.study.select(i, p.pinned, handle(w), cx)),
                    ),
            );
        }
        if pages {
            row = row.child(action("next-page", "›").text_xl().on_click(cx.listener(
                move |p, _, _, cx| {
                    p.study.first = if end >= p.study.items.len() { 0 } else { end };
                    cx.notify()
                },
            )))
        }
        Some(row)
    }
}
struct Lesson {
    item: Reading,
    idx: usize,
    owner: WeakEntity<Panel>,
    ink: Option<Drawing>,
    index: usize,
    progress: f32,
    tick: Option<Instant>,
    speed: usize,
}
impl Lesson {
    fn new(item: Reading, idx: usize, owner: WeakEntity<Panel>) -> Self {
        Self {
            item,
            idx,
            owner,
            ink: ink::load(item.ch),
            index: 0,
            progress: 0.,
            tick: Some(Instant::now()),
            speed: 1,
        }
    }
    fn jump(&mut self, n: usize, cx: &mut Context<Self>) {
        self.tick = None;
        self.index = n;
        self.progress = 1.;
        cx.notify()
    }
    fn animate(&mut self, w: &Window) {
        let (Some(last), Some(ink)) = (self.tick, &self.ink) else {
            return;
        };
        let now = Instant::now();
        let speed = [0.5, 1., 1.5, 2.][self.speed];
        self.progress +=
            now.duration_since(last).as_secs_f32().min(0.25) * speed / ink[self.index].seconds;
        self.tick = Some(now);
        if self.progress >= 1.25 {
            if self.index + 1 < ink.len() {
                self.index += 1;
                self.progress = 0.
            } else {
                self.progress = 1.;
                self.tick = None;
                return;
            }
        }
        w.request_animation_frame();
    }
}
impl Render for Lesson {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.animate(w);
        let c = self.item.ch;
        let mut choices = readings::alternatives(c);
        if !choices.contains(&self.item.sound) && self.item.sound != "—" {
            choices.push(self.item.sound);
        }
        let mut heading = div()
            .flex()
            .items_center()
            .gap_2()
            .child(
                div()
                    .text_2xl()
                    .font_weight(FontWeight::BOLD)
                    .child(c.to_string()),
            )
            .child(
                div()
                    .text_lg()
                    .text_color(rgb(0x0c7669))
                    .child(self.item.sound),
            );
        if choices.len() > 1 {
            heading = heading.child(action("read", "切换读音").on_click(cx.listener(
                move |s, _, _, cx| {
                    let i = choices
                        .iter()
                        .position(|&v| v == s.item.sound)
                        .map_or(0, |v| (v + 1) % choices.len());
                    s.item.sound = choices[i];
                    let _ = s.owner.update(cx, |p, cx| {
                        if let Some(r) = p.study.items.get_mut(s.idx).filter(|r| r.ch == s.item.ch)
                        {
                            r.sound = s.item.sound;
                            cx.notify()
                        }
                    });
                    cx.notify()
                },
            )))
        }
        let mut page = div()
            .size_full()
            .p_4()
            .bg(rgb(0xfafcfb))
            .font_family("Microsoft YaHei UI")
            .text_sm()
            .text_color(rgb(0x183f3c))
            .flex()
            .flex_col()
            .gap_3();
        let Some(ink) = self.ink.clone() else {
            return page.child(heading).child("该字暂无离线笔顺数据。");
        };
        let count = ink.len();
        let step = self.index;
        let playing = self.tick.is_some();
        let complete = step + 1 == count && self.progress >= 1.;
        let info = div()
            .flex()
            .items_center()
            .justify_between()
            .child(heading)
            .child(div().text_color(rgb(0x49736d)).child(format!(
                "第 {} 笔  /  共 {} 笔",
                step + 1,
                count
            )));
        let paper = div().flex().justify_center().child(
            div()
                .bg(white())
                .border_1()
                .border_color(rgb(0xd6ba99))
                .child(ink::paper(ink.clone(), 208., step, self.progress, true)),
        );
        let controls =
            div()
                .flex()
                .items_center()
                .justify_center()
                .gap_2()
                .child(
                    action("prev", "上一笔")
                        .on_click(cx.listener(|s, _, _, cx| s.jump(s.index.saturating_sub(1), cx))),
                )
                .child(
                    action(
                        "play",
                        if playing {
                            "暂停"
                        } else if complete {
                            "重播"
                        } else {
                            "播放"
                        },
                    )
                    .px_4()
                    .py_2()
                    .bg(rgb(0x11695d))
                    .text_color(white())
                    .hover(|d| d.bg(rgb(0x0c5148)))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        if playing {
                            s.tick = None
                        } else {
                            if complete {
                                s.index = 0;
                                s.progress = 0.
                            }
                            s.tick = Some(Instant::now())
                        }
                        cx.notify()
                    })),
                )
                .child(action("next", "下一笔").on_click(
                    cx.listener(move |s, _, _, cx| s.jump((s.index + 1).min(count - 1), cx)),
                ))
                .child(
                    action("speed", ["0.5×", "1.0×", "1.5×", "2.0×"][self.speed]).on_click(
                        cx.listener(|s, _, _, cx| {
                            s.speed = (s.speed + 1) % 4;
                            cx.notify()
                        }),
                    ),
                );
        let mut steps = div().flex().flex_wrap().gap_1().w_full();
        for i in 0..count {
            steps = steps.child(
                div()
                    .id(("step", i))
                    .flex()
                    .flex_col()
                    .items_center()
                    .w(px(68.))
                    .py_1()
                    .bg(white())
                    .rounded_md()
                    .cursor_pointer()
                    .border_1()
                    .border_color(rgb(if i == step { 0x168477 } else { 0xdce8e4 }))
                    .hover(|d| d.bg(rgb(0xe7f4ef)))
                    .child(ink::paper(ink.clone(), 53., i, 1., false))
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(0x567773))
                            .child((i + 1).to_string()),
                    )
                    .on_click(cx.listener(move |s, _, _, cx| s.jump(i, cx))),
            );
        }
        page = page
            .child(info)
            .child(paper)
            .child(controls)
            .child(div().font_weight(FontWeight::BOLD).child("笔顺分解"))
            .child(
                div()
                    .id("steps")
                    .min_h_0()
                    .flex_1()
                    .overflow_y_scroll()
                    .child(steps),
            )
            .child(
                div()
                    .text_size(px(11.))
                    .text_color(rgb(0x647b77))
                    .child("字形 © 1999 Arphic · 无担保 · 可按 data/ARPHICPL.TXT 再分发"),
            );
        page
    }
}
