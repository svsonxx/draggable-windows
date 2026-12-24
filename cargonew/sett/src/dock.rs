//! dock.rs — стыкуемые панели в стиле Visual Studio для fltk-rs.
//!
//! Что умеет:
//!  * панели можно стыковать к левому / правому / верхнему / нижнему краю;
//!  * несколько панелей в одной зоне складываются стопкой;
//!  * потянули за заголовок — панель отрывается и становится плавающей;
//!  * при перетаскивании показываются "направляющие" (4 квадрата у краёв)
//!    и полупрозрачный предпросмотр места, куда панель встанет;
//!  * "магнит": если подвести курсор к краю окна ближе чем на SNAP пикселей,
//!    панель сама прилипает к этому краю;
//!  * если навести на уже пристыкованную панель — вставка до/после неё;
//!  * размеры зон меняются перетаскиванием разделителей;
//!  * кнопка "x" скрывает панель, `set_visible` возвращает её.
//!
//! Подключение:
//!   1. положить файл в src/dock.rs, в main.rs: `mod dock;`
//!   2. создать `DockArea` на месте рабочей зоны (внутри Flex/Group — как обычный виджет);
//!   3. `dock.set_center(&canvas)` — центральное содержимое (не двигается);
//!   4. `dock.add_panel("Заголовок", &widget, DockSide::Left, 220)` — любые виджеты fltk.
//!
//! Важно: виджеты-содержимое создавайте ПОСЛЕ `window.end()` (когда нет
//! "текущей" группы) или просто передавайте их в add_panel — он сам перепривяжет.

use fltk::{
    app,
    button::Button,
    draw,
    enums::{Align, Color, Cursor, Event, Font, FrameType},
    frame::Frame,
    group::Group,
    prelude::*,
    widget::Widget,
};
use std::cell::RefCell;
use std::ops::{Deref, DerefMut};
use std::rc::Rc;

// ───────────────────────── настройки внешнего вида / поведения ─────────────────────────

const TITLE_H: i32 = 22; // высота заголовка панели
const SPLIT: i32 = 5; // толщина разделителя зоны и центра
const PANEL_GAP: i32 = 3; // зазор между панелями внутри одной зоны
const MIN_ZONE: i32 = 100; // минимальная ширина/высота зоны
const MIN_CENTER_W: i32 = 160; // минимальная ширина центра
const MIN_CENTER_H: i32 = 120; // минимальная высота центра
const DRAG_THRESHOLD: i32 = 5; // сколько пикселей тянуть, чтобы начался "отрыв"
const SNAP: i32 = 40; // дистанция "магнита" до края
const GUIDE: i32 = 30; // размер квадрата-направляющей
const GUIDE_MARGIN: i32 = 12; // отступ направляющих от краёв
const CLOSE: i32 = 16; // размер кнопки "x"

fn title_color() -> Color {
    Color::from_rgb(220, 225, 230)
}
fn title_color_active() -> Color {
    Color::from_rgb(170, 200, 240)
}

// ───────────────────────────────── публичные типы ─────────────────────────────────

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DockSide {
    Left,
    Right,
    Top,
    Bottom,
}

impl DockSide {
    const ALL: [DockSide; 4] = [
        DockSide::Left,
        DockSide::Right,
        DockSide::Top,
        DockSide::Bottom,
    ];

    fn idx(self) -> usize {
        self as usize
    }

    /// Зона — вертикальная колонка (панели лежат друг под другом)?
    fn is_column(self) -> bool {
        matches!(self, DockSide::Left | DockSide::Right)
    }
}

/// Идентификатор панели (получаете из `add_panel`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct PanelId(usize);

// ───────────────────────────────── внутренние типы ─────────────────────────────────

#[derive(Clone, Copy, Debug, Default)]
struct Rect {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

impl Rect {
    fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Rect { x, y, w, h }
    }
    fn contains(&self, px: i32, py: i32) -> bool {
        px >= self.x && px < self.x + self.w && py >= self.y && py < self.y + self.h
    }
}

struct Panel {
    group: Group,   // контейнер панели (рамка)
    title: Frame,   // заголовок — за него тянут
    close: Button,  // кнопка "x"
    content: Widget, // пользовательское содержимое
    side: Option<DockSide>, // Some — пристыкована, None — плавающая
    visible: bool,
    float: Rect, // положение/размер в плавающем режиме
}

#[derive(Clone, Copy)]
struct Session {
    panel: usize,
    off_x: i32, // смещение курсора внутри панели
    off_y: i32,
    press_x: i32,
    press_y: i32,
    active: bool, // уже вышли за порог и тянем
}

#[derive(Clone, Copy)]
struct Target {
    side: DockSide,
    index: usize,
    preview: Rect,
}

/// То, что рисует оверлей (общее с draw-замыканием).
#[derive(Default)]
struct Hint {
    show: bool,
    guides: Vec<(DockSide, Rect)>,
    active: Option<DockSide>,
    preview: Option<Rect>,
}

struct Geometry {
    zones: [Rect; 4],
    splitters: [Rect; 4],
    center: Rect,
}

// ───────────────────────────────── геометрия ─────────────────────────────────

fn geometry(host: Rect, present: [bool; 4], sizes: [i32; 4]) -> Geometry {
    let has = |s: DockSide| present[s.idx()];
    let sp = |s: DockSide| if has(s) { SPLIT } else { 0 };
    let size = |s: DockSide| if has(s) { sizes[s.idx()] } else { 0 };

    let mut l = size(DockSide::Left);
    let mut r = size(DockSide::Right);
    let mut t = size(DockSide::Top);
    let mut b = size(DockSide::Bottom);

    // если окно сжали — пропорционально ужимаем зоны
    let avail_w = (host.w - MIN_CENTER_W - sp(DockSide::Left) - sp(DockSide::Right)).max(0);
    if l + r > avail_w {
        let total = l + r;
        l = l * avail_w / total;
        r = avail_w - l;
    }
    let avail_h = (host.h - MIN_CENTER_H - sp(DockSide::Top) - sp(DockSide::Bottom)).max(0);
    if t + b > avail_h {
        let total = t + b;
        t = t * avail_h / total;
        b = avail_h - t;
    }

    // левая/правая зоны — на всю высоту, верхняя/нижняя — между ними (как в VS)
    let mid_x = host.x + l + sp(DockSide::Left);
    let mid_end = host.x + host.w - r - sp(DockSide::Right);
    let mid_w = (mid_end - mid_x).max(0);
    let c_top = host.y + t + sp(DockSide::Top);
    let c_bottom = host.y + host.h - b - sp(DockSide::Bottom);

    let mut zones = [Rect::default(); 4];
    let mut splitters = [Rect::default(); 4];

    zones[DockSide::Left.idx()] = Rect::new(host.x, host.y, l, host.h);
    zones[DockSide::Right.idx()] = Rect::new(host.x + host.w - r, host.y, r, host.h);
    zones[DockSide::Top.idx()] = Rect::new(mid_x, host.y, mid_w, t);
    zones[DockSide::Bottom.idx()] = Rect::new(mid_x, host.y + host.h - b, mid_w, b);

    splitters[DockSide::Left.idx()] = Rect::new(host.x + l, host.y, SPLIT, host.h);
    splitters[DockSide::Right.idx()] = Rect::new(mid_end, host.y, SPLIT, host.h);
    splitters[DockSide::Top.idx()] = Rect::new(mid_x, host.y + t, mid_w, SPLIT);
    splitters[DockSide::Bottom.idx()] = Rect::new(mid_x, c_bottom, mid_w, SPLIT);

    Geometry {
        zones,
        splitters,
        center: Rect::new(mid_x, c_top, mid_w, (c_bottom - c_top).max(0)),
    }
}

/// i-й слот из n в зоне (панели делят зону поровну).
fn slot(zone: Rect, side: DockSide, n: usize, i: usize) -> Rect {
    let n = n.max(1) as i32;
    let i = (i as i32).min(n - 1);
    if side.is_column() {
        let h = (zone.h - PANEL_GAP * (n - 1)) / n;
        let y = zone.y + i * (h + PANEL_GAP);
        let hh = if i == n - 1 { zone.y + zone.h - y } else { h };
        Rect::new(zone.x, y, zone.w, hh.max(0))
    } else {
        let w = (zone.w - PANEL_GAP * (n - 1)) / n;
        let x = zone.x + i * (w + PANEL_GAP);
        let ww = if i == n - 1 { zone.x + zone.w - x } else { w };
        Rect::new(x, zone.y, ww.max(0), zone.h)
    }
}

fn guide_rects(host: Rect) -> [(DockSide, Rect); 4] {
    let cx = host.x + host.w / 2 - GUIDE / 2;
    let cy = host.y + host.h / 2 - GUIDE / 2;
    [
        (
            DockSide::Left,
            Rect::new(host.x + GUIDE_MARGIN, cy, GUIDE, GUIDE),
        ),
        (
            DockSide::Right,
            Rect::new(host.x + host.w - GUIDE_MARGIN - GUIDE, cy, GUIDE, GUIDE),
        ),
        (
            DockSide::Top,
            Rect::new(cx, host.y + GUIDE_MARGIN, GUIDE, GUIDE),
        ),
        (
            DockSide::Bottom,
            Rect::new(cx, host.y + host.h - GUIDE_MARGIN - GUIDE, GUIDE, GUIDE),
        ),
    ]
}

/// Расставить части панели внутри прямоугольника r.
fn place(p: &mut Panel, r: Rect) {
    p.group.resize(r.x, r.y, r.w, r.h);
    p.title
        .resize(r.x + 1, r.y + 1, (r.w - 2).max(0), TITLE_H - 1);
    p.close
        .resize(r.x + r.w - CLOSE - 4, r.y + 4, CLOSE, CLOSE);
    p.content.resize(
        r.x + 1,
        r.y + TITLE_H,
        (r.w - 2).max(0),
        (r.h - TITLE_H - 1).max(0),
    );
    p.group.show();
}

// ───────────────────────────────── отрисовка оверлея ─────────────────────────────────

fn draw_hint(h: &Hint) {
    if !h.show {
        return;
    }
    // предпросмотр: "штриховка" (прозрачность имитируем полосами) + рамка
    if let Some(p) = h.preview {
        draw::push_clip(p.x, p.y, p.w, p.h);
        draw::set_draw_color(Color::from_rgb(130, 175, 235));
        let mut y = p.y;
        while y < p.y + p.h {
            draw::draw_line(p.x, y, p.x + p.w, y);
            y += 3;
        }
        draw::pop_clip();
        draw::set_draw_color(Color::from_rgb(0, 100, 210));
        draw::set_line_style(draw::LineStyle::Solid, 3);
        draw::draw_rect(p.x + 1, p.y + 1, (p.w - 2).max(1), (p.h - 2).max(1));
        draw::set_line_style(draw::LineStyle::Solid, 1);
    }
    // направляющие
    for (side, r) in h.guides.iter() {
        let bg = if h.active == Some(*side) {
            Color::from_rgb(0, 122, 204)
        } else {
            Color::from_rgb(70, 80, 100)
        };
        draw::draw_rect_fill(r.x, r.y, r.w, r.h, bg);
        draw::set_draw_color(Color::White);
        draw::draw_rect(r.x, r.y, r.w, r.h);
        let cx = r.x + r.w / 2;
        let cy = r.y + r.h / 2;
        match side {
            DockSide::Left => {
                for k in 0..7 {
                    draw::draw_line(cx - 5 + k, cy - k, cx - 5 + k, cy + k);
                }
            }
            DockSide::Right => {
                for k in 0..7 {
                    draw::draw_line(cx + 5 - k, cy - k, cx + 5 - k, cy + k);
                }
            }
            DockSide::Top => {
                for k in 0..7 {
                    draw::draw_line(cx - k, cy - 5 + k, cx + k, cy - 5 + k);
                }
            }
            DockSide::Bottom => {
                for k in 0..7 {
                    draw::draw_line(cx - k, cy + 5 - k, cx + k, cy + 5 - k);
                }
            }
        }
    }
}

// ───────────────────────────────── состояние ─────────────────────────────────

struct State {
    host: Group,
    overlay: Frame,
    center: Option<Widget>,
    splitters: [Frame; 4],
    panels: Vec<Panel>,
    zones: [Vec<usize>; 4], // id панелей в каждой зоне, по порядку
    sizes: [i32; 4],        // ширина/высота каждой зоны
    session: Option<Session>,
    target: Option<Target>,
    hint: Rc<RefCell<Hint>>,
}

impl State {
    fn host_rect(&self) -> Rect {
        Rect::new(self.host.x(), self.host.y(), self.host.w(), self.host.h())
    }

    fn present(&self) -> [bool; 4] {
        [
            !self.zones[0].is_empty(),
            !self.zones[1].is_empty(),
            !self.zones[2].is_empty(),
            !self.zones[3].is_empty(),
        ]
    }

    fn layout(&mut self) {
        let r = self.host_rect();
        self.layout_in(r);
    }

    /// Пересчитать положение всего. Вызывается при любом изменении.
    fn layout_in(&mut self, host: Rect) {
        let geo = geometry(host, self.present(), self.sizes);

        if let Some(c) = self.center.as_mut() {
            c.resize(geo.center.x, geo.center.y, geo.center.w, geo.center.h);
        }

        for side in DockSide::ALL {
            let i = side.idx();
            let n = self.zones[i].len();

            if n > 0 {
                let r = geo.splitters[i];
                self.splitters[i].resize(r.x, r.y, r.w, r.h);
                self.splitters[i].show();
            } else {
                self.splitters[i].hide();
            }

            for (k, &pid) in self.zones[i].iter().enumerate() {
                let r = slot(geo.zones[i], side, n, k);
                place(&mut self.panels[pid], r);
            }
        }

        // плавающие и скрытые
        for p in self.panels.iter_mut() {
            if !p.visible {
                p.group.hide();
                continue;
            }
            if p.side.is_none() {
                let w = p.float.w.min(host.w);
                let h = p.float.h.min(host.h);
                let x = p.float.x.clamp(host.x, host.x + host.w - w);
                let y = p.float.y.clamp(host.y, host.y + host.h - h);
                place(p, Rect::new(x, y, w, h));
            }
        }

        self.overlay.resize(host.x, host.y, host.w, host.h);
        self.host.redraw();
    }

    /// Поднять панель поверх остальных (оверлей всегда самый верхний).
    fn raise(&mut self, id: usize) {
        let g = self.panels[id].group.clone();
        self.host.add(&g);
        let o = self.overlay.clone();
        self.host.add(&o);
    }

    /// Восстановить порядок: центр < панели < оверлей.
    fn restack(&mut self) {
        let groups: Vec<Group> = self.panels.iter().map(|p| p.group.clone()).collect();
        for g in groups {
            self.host.add(&g);
        }
        let o = self.overlay.clone();
        self.host.add(&o);
    }

    fn undock(&mut self, id: usize) {
        if let Some(side) = self.panels[id].side.take() {
            self.zones[side.idx()].retain(|&p| p != id);
        }
    }

    fn dock_into(&mut self, id: usize, side: DockSide, index: usize) {
        self.undock(id);
        let visible = {
            let p = &mut self.panels[id];
            p.side = Some(side);
            p.group.set_frame(FrameType::BorderBox);
            p.visible
        };
        if visible {
            let list = &mut self.zones[side.idx()];
            let index = index.min(list.len());
            list.insert(index, id);
        }
    }

    fn float_out(&mut self, id: usize) {
        self.undock(id);
        self.panels[id].group.set_frame(FrameType::UpBox);
    }

    fn set_visible(&mut self, id: usize, vis: bool) {
        if self.panels[id].visible == vis {
            return;
        }
        self.panels[id].visible = vis;
        let side = self.panels[id].side;
        if vis {
            if let Some(side) = side {
                self.zones[side.idx()].push(id);
            }
        } else {
            if let Some(side) = side {
                self.zones[side.idx()].retain(|&p| p != id);
            }
            self.panels[id].group.hide();
        }
        self.layout();
    }

    // ───── перетаскивание панели за заголовок ─────

    fn begin_session(&mut self, id: usize, mx: i32, my: i32) {
        let (gx, gy) = {
            let g = &self.panels[id].group;
            (g.x(), g.y())
        };
        self.session = Some(Session {
            panel: id,
            off_x: mx - gx,
            off_y: my - gy,
            press_x: mx,
            press_y: my,
            active: false,
        });
    }

    fn drag_to(&mut self, mx: i32, my: i32) {
        let Some(mut s) = self.session else {
            return;
        };

        if !s.active {
            if (mx - s.press_x).abs() < DRAG_THRESHOLD && (my - s.press_y).abs() < DRAG_THRESHOLD {
                return;
            }
            s.active = true;
            self.start_floating(&mut s);
        }
        self.session = Some(s);

        {
            let p = &mut self.panels[s.panel];
            p.float.x = mx - s.off_x;
            p.float.y = my - s.off_y;
        }
        self.update_target(mx, my);
        self.layout();
    }

    /// Первый "настоящий" сдвиг: отрываем панель от зоны и делаем плавающей.
    fn start_floating(&mut self, s: &mut Session) {
        let id = s.panel;
        let was_docked = self.panels[id].side.is_some();
        if was_docked {
            let old_w = self.panels[id].group.w().max(1);
            let new_w = self.panels[id].float.w;
            s.off_x = (s.off_x * new_w / old_w).clamp(20, (new_w - 20).max(20));
            s.off_y = s.off_y.min(TITLE_H - 2);
        }
        self.float_out(id);
        self.panels[id].title.set_color(title_color_active());
        self.raise(id);
        self.overlay.show();
        self.hint.borrow_mut().show = true;
    }

    fn target_for(&self, side: DockSide, index: usize) -> Target {
        let mut present = self.present();
        present[side.idx()] = true;
        let geo = geometry(self.host_rect(), present, self.sizes);
        let n = self.zones[side.idx()].len() + 1;
        Target {
            side,
            index,
            preview: slot(geo.zones[side.idx()], side, n, index),
        }
    }

    /// Куда встанет панель, если отпустить кнопку прямо сейчас?
    fn update_target(&mut self, mx: i32, my: i32) {
        let host = self.host_rect();
        let guides = guide_rects(host);
        let mut active: Option<DockSide> = None;
        let mut target: Option<Target> = None;

        // 1. курсор на направляющей
        for (side, r) in guides.iter() {
            if r.contains(mx, my) {
                active = Some(*side);
                target = Some(self.target_for(*side, self.zones[side.idx()].len()));
                break;
            }
        }

        // 2. курсор над уже пристыкованной панелью — вставка до/после неё
        if target.is_none() {
            'outer: for side in DockSide::ALL {
                for (i, &pid) in self.zones[side.idx()].iter().enumerate() {
                    let g = &self.panels[pid].group;
                    let r = Rect::new(g.x(), g.y(), g.w(), g.h());
                    if r.contains(mx, my) {
                        let before = if side.is_column() {
                            my < r.y + r.h / 2
                        } else {
                            mx < r.x + r.w / 2
                        };
                        let index = if before { i } else { i + 1 };
                        target = Some(self.target_for(side, index));
                        break 'outer;
                    }
                }
            }
        }

        // 3. "магнит": курсор близко к краю окна
        if target.is_none() && host.contains(mx, my) {
            let d = [
                (mx - host.x, DockSide::Left),
                (host.x + host.w - mx, DockSide::Right),
                (my - host.y, DockSide::Top),
                (host.y + host.h - my, DockSide::Bottom),
            ];
            let (dist, side) = d.iter().copied().min_by_key(|(dd, _)| *dd).unwrap();
            if dist < SNAP {
                active = Some(side);
                target = Some(self.target_for(side, self.zones[side.idx()].len()));
            }
        }

        self.target = target;
        let mut h = self.hint.borrow_mut();
        h.show = true;
        h.guides = guides.to_vec();
        h.active = active;
        h.preview = target.map(|t| t.preview);
    }

    fn end_session(&mut self) {
        let Some(s) = self.session.take() else {
            return;
        };
        let id = s.panel;
        self.panels[id].title.set_color(title_color());
        self.panels[id].title.redraw();

        if s.active {
            if let Some(t) = self.target.take() {
                self.dock_into(id, t.side, t.index);
            }
            self.overlay.hide();
            *self.hint.borrow_mut() = Hint::default();
            self.layout();
        } else if self.panels[id].side.is_none() {
            // просто клик по плавающей панели — поднимаем наверх
            self.raise(id);
            self.host.redraw();
        }
    }

    // ───── изменение размера зон ─────

    fn drag_splitter(&mut self, side: DockSide, mx: i32, my: i32) {
        let host = self.host_rect();
        let present = self.present();
        let opp = |s: DockSide| -> i32 {
            if present[s.idx()] {
                self.sizes[s.idx()] + SPLIT
            } else {
                0
            }
        };
        let (want, limit) = match side {
            DockSide::Left => (
                mx - host.x - SPLIT / 2,
                host.w - MIN_CENTER_W - SPLIT - opp(DockSide::Right),
            ),
            DockSide::Right => (
                host.x + host.w - mx - SPLIT / 2,
                host.w - MIN_CENTER_W - SPLIT - opp(DockSide::Left),
            ),
            DockSide::Top => (
                my - host.y - SPLIT / 2,
                host.h - MIN_CENTER_H - SPLIT - opp(DockSide::Bottom),
            ),
            DockSide::Bottom => (
                host.y + host.h - my - SPLIT / 2,
                host.h - MIN_CENTER_H - SPLIT - opp(DockSide::Top),
            ),
        };
        self.sizes[side.idx()] = want.min(limit).max(MIN_ZONE);
        self.layout();
    }
}

// ───────────────────────────────── обработчики событий ─────────────────────────────────

fn set_cursor<W: WidgetExt>(w: &W, c: Cursor) {
    if let Some(mut win) = w.window() {
        win.set_cursor(c);
    }
}

fn attach_title(title: &mut Frame, id: usize, st: Rc<RefCell<State>>) {
    title.handle(move |t, ev| match ev {
        Event::Enter => {
            set_cursor(&*t, Cursor::Move);
            true
        }
        Event::Leave => {
            set_cursor(&*t, Cursor::Default);
            true
        }
        Event::Push if app::event_button() == 1 => {
            st.borrow_mut()
                .begin_session(id, app::event_x(), app::event_y());
            true
        }
        Event::Drag => {
            st.borrow_mut().drag_to(app::event_x(), app::event_y());
            true
        }
        Event::Released => {
            st.borrow_mut().end_session();
            set_cursor(&*t, Cursor::Default);
            true
        }
        _ => false,
    });
}

fn attach_splitter(f: &mut Frame, side: DockSide, st: Rc<RefCell<State>>) {
    f.handle(move |w, ev| match ev {
        Event::Enter => {
            set_cursor(
                &*w,
                if side.is_column() {
                    Cursor::WE
                } else {
                    Cursor::NS
                },
            );
            true
        }
        Event::Leave | Event::Released => {
            set_cursor(&*w, Cursor::Default);
            true
        }
        Event::Push => true,
        Event::Drag => {
            st.borrow_mut()
                .drag_splitter(side, app::event_x(), app::event_y());
            true
        }
        _ => false,
    });
}

// ───────────────────────────────── публичный компонент ─────────────────────────────────

/// Область стыковки. Ведёт себя как обычная `Group` (через Deref),
/// поэтому её можно класть в Flex/Window/Group как любой виджет.
#[derive(Clone)]
pub struct DockArea {
    host: Group,
    state: Rc<RefCell<State>>,
}

impl Default for DockArea {
    fn default() -> Self {
        Self::new(0, 0, 0, 0)
    }
}

impl Deref for DockArea {
    type Target = Group;
    fn deref(&self) -> &Group {
        &self.host
    }
}

impl DerefMut for DockArea {
    fn deref_mut(&mut self) -> &mut Group {
        &mut self.host
    }
}

impl DockArea {
    pub fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        let mut host = Group::new(x, y, w, h, "");
        // Фон нужен, иначе за двигающейся панелью остаются "хвосты".
        host.set_frame(FrameType::FlatBox);
        host.set_color(Color::BackGround);

        let splitters: [Frame; 4] = std::array::from_fn(|_| {
            let mut f = Frame::new(0, 0, SPLIT, SPLIT, "");
            f.set_frame(FrameType::FlatBox);
            f.set_color(Color::from_rgb(196, 202, 210));
            f.hide();
            f
        });

        let hint = Rc::new(RefCell::new(Hint::default()));
        let mut overlay = Frame::new(x, y, w, h, "");
        {
            let hint = hint.clone();
            overlay.draw(move |_| draw_hint(&hint.borrow()));
        }
        overlay.hide();

        host.end(); // чтобы виджеты, созданные позже, не падали внутрь host

        let state = Rc::new(RefCell::new(State {
            host: host.clone(),
            overlay: overlay.clone(),
            center: None,
            splitters: splitters.clone(),
            panels: Vec::new(),
            zones: Default::default(),
            sizes: [220, 240, 160, 180], // Left, Right, Top, Bottom по умолчанию
            session: None,
            target: None,
            hint,
        }));

        let mut sp = splitters;
        for (i, side) in DockSide::ALL.iter().enumerate() {
            attach_splitter(&mut sp[i], *side, state.clone());
        }

        {
            let st = state.clone();
            host.resize_callback(move |_, x, y, w, h| {
                if let Ok(mut s) = st.try_borrow_mut() {
                    s.layout_in(Rect::new(x, y, w, h));
                }
            });
        }

        DockArea { host, state }
    }

    /// Центральное содержимое (рабочая область). Оно не стыкуется и не двигается.
    pub fn set_center<W: WidgetExt>(&self, w: &W) {
        let mut st = self.state.borrow_mut();
        st.host.add(w);
        st.center = Some(w.as_base_widget());
        st.restack();
        st.layout();
    }

    /// Добавить панель. `size` — начальная ширина (Left/Right) или высота (Top/Bottom)
    /// зоны, если в ней это первая панель.
    pub fn add_panel<W: WidgetExt>(
        &self,
        title: &str,
        content: &W,
        side: DockSide,
        size: i32,
    ) -> PanelId {
        let id = self.state.borrow().panels.len();

        let mut group = Group::new(0, 0, 200, 200, "");
        group.set_frame(FrameType::BorderBox);

        let mut bar = Frame::new(0, 0, 200, TITLE_H, "");
        bar.set_frame(FrameType::FlatBox);
        bar.set_color(title_color());
        bar.set_align(Align::Left | Align::Inside);
        bar.set_label_font(Font::HelveticaBold);
        bar.set_label_size(11);
        bar.set_label(&format!("  {}", title));

        let mut close = Button::new(0, 0, CLOSE, CLOSE, "x");
        close.set_frame(FrameType::FlatBox);
        close.set_color(title_color());
        close.set_label_size(11);
        close.clear_visible_focus();
        {
            let st = self.state.clone();
            close.set_callback(move |_| {
                st.borrow_mut().set_visible(id, false);
            });
        }

        group.end();
        group.add(content);

        attach_title(&mut bar, id, self.state.clone());

        let mut st = self.state.borrow_mut();
        let host = st.host_rect();
        st.panels.push(Panel {
            group,
            title: bar,
            close,
            content: content.as_base_widget(),
            side: None,
            visible: true,
            float: Rect::new(host.x + 80, host.y + 80, 300, 240),
        });
        if st.zones[side.idx()].is_empty() {
            st.sizes[side.idx()] = size;
        }
        st.dock_into(id, side, usize::MAX);
        st.raise(id);
        st.layout();

        PanelId(id)
    }

    pub fn set_visible(&self, id: PanelId, visible: bool) {
        self.state.borrow_mut().set_visible(id.0, visible);
    }

    pub fn is_visible(&self, id: PanelId) -> bool {
        self.state.borrow().panels[id.0].visible
    }

    /// Пристыковать панель программно (в конец зоны).
    pub fn dock_panel(&self, id: PanelId, side: DockSide) {
        let mut st = self.state.borrow_mut();
        st.dock_into(id.0, side, usize::MAX);
        st.layout();
    }

    /// Сделать панель плавающей программно.
    pub fn float_panel(&self, id: PanelId) {
        let mut st = self.state.borrow_mut();
        st.float_out(id.0);
        st.raise(id.0);
        st.layout();
    }

    /// Принудительно пересчитать раскладку (например, после `show()` окна).
    pub fn relayout(&self) {
        self.state.borrow_mut().layout();
    }
}
