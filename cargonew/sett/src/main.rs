mod dock;

use dock::{DockArea, DockSide, PanelId};
use fltk::{
    app,
    button::Button,
    draw,
    enums::{Align, Color, Event, FrameType},
    frame::Frame,
    group::{Flex, FlexType},
    input::Input,
    menu::SysMenuBar,
    prelude::*,
    text::{TextBuffer, TextDisplay},
    tree::Tree,
    window::Window,
};
use std::cell::RefCell;
use std::rc::Rc;

#[derive(Clone)]
struct ScadaNode {
    id: usize,
    name: String,
    tag: String,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    color: Color,
}

#[derive(Clone, Copy)]
enum Msg {
    NodeSelected(usize),
    PropertyChanged,
    AddPump,
    AddSensor,
    TogglePanel(PanelId),
}

fn main() {
    let app = app::App::default().with_scheme(app::Scheme::Gtk);
    let (s, r) = app::channel::<Msg>();

    let mut wind = Window::default()
        .with_size(1050, 680)
        .with_label("Mini SCADA Studio — стыкуемые панели");
    wind.make_resizable(true);

    let mut root = Flex::default_fill().with_type(FlexType::Column);
    root.set_pad(0);

    // 1. Верхнее меню
    let mut menubar = SysMenuBar::default();
    menubar.add_emit(
        "Вставка/Добавить насос",
        fltk::enums::Shortcut::None,
        fltk::menu::MenuFlag::Normal,
        s,
        Msg::AddPump,
    );
    menubar.add_emit(
        "Вставка/Добавить датчик",
        fltk::enums::Shortcut::None,
        fltk::menu::MenuFlag::Normal,
        s,
        Msg::AddSensor,
    );
    root.fixed(&menubar, 28);

    // 2. Панель инструментов
    let mut toolbar = Flex::default().with_type(FlexType::Row);
    toolbar.set_margins(6, 4, 6, 4);
    toolbar.set_pad(6);
    let mut btn_add_pump = Button::default().with_label("+ Насос");
    btn_add_pump.emit(s, Msg::AddPump);
    toolbar.fixed(&btn_add_pump, 90);

    let mut btn_add_sensor = Button::default().with_label("+ Датчик");
    btn_add_sensor.emit(s, Msg::AddSensor);
    toolbar.fixed(&btn_add_sensor, 90);

    let _tb_spacer = Frame::default();
    toolbar.end();
    root.fixed(&toolbar, 36);

    // 3. Рабочая зона IDE — теперь это DockArea.
    //    Она создаётся прямо во Flex и занимает всё свободное место.
    let dock = DockArea::default();

    // 4. Нижняя строка состояния
    let mut status = Frame::default().with_label(
        " Тяните панели за заголовки: к краю окна — пристыковать, в середину — плавающее окно.",
    );
    status.set_align(Align::Left | Align::Inside);
    status.set_frame(FrameType::ThinUpBox);
    root.fixed(&status, 24);

    root.end();
    wind.end();

    // ─────────── Состояние мнемосхемы ───────────
    let nodes = Rc::new(RefCell::new(vec![
        ScadaNode {
            id: 1,
            name: "Насос Н-1".into(),
            tag: "PLC1.Pump1_Run".into(),
            x: 80,
            y: 80,
            w: 110,
            h: 65,
            color: Color::from_rgb(70, 130, 180),
        },
        ScadaNode {
            id: 2,
            name: "Датчик ДД-1".into(),
            tag: "PLC1.Press_Out".into(),
            x: 260,
            y: 160,
            w: 110,
            h: 55,
            color: Color::from_rgb(60, 179, 113),
        },
    ]));
    let selected_id = Rc::new(RefCell::new(Some(1usize)));

    // ─────────── Панель: дерево проекта ───────────
    let mut tree = Tree::default();
    tree.set_root_label("Проект: Котельная №1");
    tree.add("Мнемосхемы/Главный экран");
    tree.add("ПЛК и теги/PLC1.Pump1_Run");
    tree.add("ПЛК и теги/PLC1.Press_Out");
    let tree_id = dock.add_panel("Дерево проекта", &tree, DockSide::Left, 220);

    // ─────────── Центр: холст мнемосхемы ───────────
    let mut canvas = Frame::default();
    canvas.set_frame(FrameType::DownBox);
    canvas.set_color(Color::from_rgb(245, 247, 250));

    let nodes_draw = nodes.clone();
    let sel_draw = selected_id.clone();
    canvas.draw(move |c| {
        draw::draw_box(c.frame(), c.x(), c.y(), c.w(), c.h(), c.color());
        draw::push_clip(c.x() + 2, c.y() + 2, c.w() - 4, c.h() - 4);

        draw::set_draw_color(Color::from_rgb(225, 230, 235));
        for gx in (c.x()..c.x() + c.w()).step_by(20) {
            draw::draw_line(gx, c.y(), gx, c.y() + c.h());
        }
        for gy in (c.y()..c.y() + c.h()).step_by(20) {
            draw::draw_line(c.x(), gy, c.x() + c.w(), gy);
        }

        let list = nodes_draw.borrow();
        let current_sel = *sel_draw.borrow();

        if list.len() >= 2 {
            draw::set_draw_color(Color::Dark3);
            draw::set_line_style(draw::LineStyle::Solid, 3);
            let x1 = c.x() + list[0].x + list[0].w;
            let y1 = c.y() + list[0].y + list[0].h / 2;
            let x2 = c.x() + list[1].x;
            let y2 = c.y() + list[1].y + list[1].h / 2;
            draw::draw_line(x1, y1, x2, y1);
            draw::draw_line(x2, y1, x2, y2);
            draw::set_line_style(draw::LineStyle::Solid, 1);
        }

        for node in list.iter() {
            let nx = c.x() + node.x;
            let ny = c.y() + node.y;

            draw::draw_rect_fill(nx, ny, node.w, node.h, node.color);

            if current_sel == Some(node.id) {
                draw::set_draw_color(Color::Red);
                draw::set_line_style(draw::LineStyle::Dash, 2);
                draw::draw_rect(nx - 2, ny - 2, node.w + 4, node.h + 4);
                draw::set_line_style(draw::LineStyle::Solid, 1);
            } else {
                draw::set_draw_color(Color::Black);
                draw::draw_rect(nx, ny, node.w, node.h);
            }

            draw::set_draw_color(Color::White);
            draw::set_font(fltk::enums::Font::HelveticaBold, 12);
            draw::draw_text2(&node.name, nx + 5, ny + 6, node.w - 10, 20, Align::Left);
            draw::set_font(fltk::enums::Font::Helvetica, 10);
            draw::draw_text2(&node.tag, nx + 5, ny + 28, node.w - 10, 20, Align::Left);
        }

        draw::pop_clip();
    });

    // Перетаскивание элементов на холсте
    let nodes_ev = nodes.clone();
    let sel_ev = selected_id.clone();
    let mut drag_offset = (0, 0);
    let mut is_dragging = false;

    canvas.handle(move |c, ev| match ev {
        Event::Push => {
            let mx = app::event_x() - c.x();
            let my = app::event_y() - c.y();
            let mut found = None;

            for node in nodes_ev.borrow().iter().rev() {
                if mx >= node.x && mx <= node.x + node.w && my >= node.y && my <= node.y + node.h {
                    found = Some((node.id, mx - node.x, my - node.y));
                    break;
                }
            }

            if let Some((id, dx, dy)) = found {
                *sel_ev.borrow_mut() = Some(id);
                drag_offset = (dx, dy);
                is_dragging = true;
                s.send(Msg::NodeSelected(id));
                c.redraw();
                true
            } else {
                false
            }
        }
        Event::Drag => {
            if is_dragging {
                let sel = *sel_ev.borrow();
                if let Some(id) = sel {
                    let mx = app::event_x() - c.x();
                    let my = app::event_y() - c.y();
                    if let Some(node) = nodes_ev.borrow_mut().iter_mut().find(|n| n.id == id) {
                        node.x = mx - drag_offset.0;
                        node.y = my - drag_offset.1;
                    }
                    s.send(Msg::NodeSelected(id));
                    c.redraw();
                }
                true
            } else {
                false
            }
        }
        Event::Released => {
            is_dragging = false;
            true
        }
        _ => false,
    });
    dock.set_center(&canvas);

    // ─────────── Панель: инспектор свойств ───────────
    let mut insp_body = Flex::default().with_type(FlexType::Column);
    insp_body.set_margins(8, 8, 8, 8);
    insp_body.set_pad(6);

    let mut lbl_name = Frame::default().with_label("Название объекта:");
    lbl_name.set_align(Align::Left | Align::Inside);
    insp_body.fixed(&lbl_name, 20);
    let mut inp_name = Input::default();
    inp_name.emit(s, Msg::PropertyChanged);
    insp_body.fixed(&inp_name, 28);

    let mut lbl_tag = Frame::default().with_label("Привязка к тегу ПЛК:");
    lbl_tag.set_align(Align::Left | Align::Inside);
    insp_body.fixed(&lbl_tag, 20);
    let mut inp_tag = Input::default();
    inp_tag.emit(s, Msg::PropertyChanged);
    insp_body.fixed(&inp_tag, 28);

    let mut lbl_pos = Frame::default().with_label("Координаты: X: 80, Y: 80");
    lbl_pos.set_align(Align::Left | Align::Inside);
    insp_body.fixed(&lbl_pos, 24);

    let _prop_spacer = Frame::default();
    insp_body.end();
    let insp_id = dock.add_panel("Инспектор", &insp_body, DockSide::Right, 240);

    // ─────────── Панель: журнал (снизу) ───────────
    let mut log_buf = TextBuffer::default();
    log_buf.set_text("[12:00:01] Проект загружен\n[12:00:02] Связь с PLC1 установлена\n");
    let mut log = TextDisplay::default();
    log.set_buffer(log_buf);
    let log_id = dock.add_panel("Журнал событий", &log, DockSide::Bottom, 150);

    // ─────────── Меню "Вид": показать/скрыть панели ───────────
    menubar.add_emit(
        "Вид/Дерево проекта",
        fltk::enums::Shortcut::None,
        fltk::menu::MenuFlag::Normal,
        s,
        Msg::TogglePanel(tree_id),
    );
    menubar.add_emit(
        "Вид/Инспектор",
        fltk::enums::Shortcut::None,
        fltk::menu::MenuFlag::Normal,
        s,
        Msg::TogglePanel(insp_id),
    );
    menubar.add_emit(
        "Вид/Журнал событий",
        fltk::enums::Shortcut::None,
        fltk::menu::MenuFlag::Normal,
        s,
        Msg::TogglePanel(log_id),
    );

    wind.show();
    dock.relayout();

    s.send(Msg::NodeSelected(1));

    while app.wait() {
        if let Some(msg) = r.recv() {
            match msg {
                Msg::TogglePanel(id) => {
                    dock.set_visible(id, !dock.is_visible(id));
                }
                Msg::NodeSelected(id) => {
                    if let Some(node) = nodes.borrow().iter().find(|n| n.id == id) {
                        inp_name.set_value(&node.name);
                        inp_tag.set_value(&node.tag);
                        lbl_pos.set_label(&format!("Координаты: X: {}, Y: {}", node.x, node.y));
                    }
                }
                Msg::PropertyChanged => {
                    let sel = *selected_id.borrow();
                    if let Some(id) = sel {
                        if let Some(node) = nodes.borrow_mut().iter_mut().find(|n| n.id == id) {
                            node.name = inp_name.value();
                            node.tag = inp_tag.value();
                        }
                        canvas.redraw();
                    }
                }
                Msg::AddPump => {
                    let next_id = nodes.borrow().len() + 1;
                    nodes.borrow_mut().push(ScadaNode {
                        id: next_id,
                        name: format!("Насос Н-{}", next_id),
                        tag: format!("PLC1.Pump{}", next_id),
                        x: 60 + (next_id as i32 * 20),
                        y: 60 + (next_id as i32 * 20),
                        w: 110,
                        h: 65,
                        color: Color::from_rgb(70, 130, 180),
                    });
                    *selected_id.borrow_mut() = Some(next_id);
                    s.send(Msg::NodeSelected(next_id));
                    canvas.redraw();
                }
                Msg::AddSensor => {
                    let next_id = nodes.borrow().len() + 1;
                    nodes.borrow_mut().push(ScadaNode {
                        id: next_id,
                        name: format!("Датчик Д-{}", next_id),
                        tag: format!("PLC1.Sens{}", next_id),
                        x: 100 + (next_id as i32 * 20),
                        y: 100 + (next_id as i32 * 20),
                        w: 110,
                        h: 55,
                        color: Color::from_rgb(60, 179, 113),
                    });
                    *selected_id.borrow_mut() = Some(next_id);
                    s.send(Msg::NodeSelected(next_id));
                    canvas.redraw();
                }
            }
        }
    }
}
