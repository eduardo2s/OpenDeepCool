//! Custom Cairo widget that renders the DeepCool LP-Series 14x14 LED Dot Matrix
//! both as a realistic hardware live preview and as an interactive pixel editor.

use crate::config::Matrix14;
use gtk4::cairo;
use gtk4::prelude::*;
use gtk4::{DrawingArea, EventControllerMotion, GestureDrag};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

pub struct MatrixWidget {
    pub area: DrawingArea,
    pub matrix: Rc<RefCell<Matrix14>>,
}

impl MatrixWidget {
    /// Creates a live hardware preview widget (non-interactive, realistic pump-head bezel).
    pub fn new_preview(size_px: i32, initial: Matrix14) -> Self {
        let matrix = Rc::new(RefCell::new(initial));
        let area = DrawingArea::new();
        area.set_content_width(size_px);
        area.set_content_height(size_px);
        area.set_halign(gtk4::Align::Center);
        area.set_valign(gtk4::Align::Center);

        let m_draw = Rc::clone(&matrix);
        area.set_draw_func(move |_area, cr, width, height| {
            draw_led_matrix(cr, width as f64, height as f64, &m_draw.borrow(), false, None);
        });

        Self { area, matrix }
    }

    /// Creates an interactive 14x14 pixel art editor canvas (click & drag to paint/erase + hover ring).
    pub fn new_editor<F>(size_px: i32, initial: Matrix14, on_change: F) -> Self
    where
        F: Fn(&Matrix14, bool) + 'static,
    {
        let matrix = Rc::new(RefCell::new(initial));
        let hovered: Rc<Cell<Option<(usize, usize)>>> = Rc::new(Cell::new(None));
        let area = DrawingArea::new();
        area.set_content_width(size_px);
        area.set_content_height(size_px);
        area.set_halign(gtk4::Align::Center);
        area.set_valign(gtk4::Align::Center);
        area.set_cursor_from_name(Some("crosshair"));

        let m_draw = Rc::clone(&matrix);
        let h_draw = Rc::clone(&hovered);
        area.set_draw_func(move |_area, cr, width, height| {
            draw_led_matrix(
                cr,
                width as f64,
                height as f64,
                &m_draw.borrow(),
                true,
                h_draw.get(),
            );
        });

        // Hover tracking for visual cursor ring
        let motion = EventControllerMotion::new();
        {
            let h = Rc::clone(&hovered);
            let a = area.clone();
            motion.connect_motion(move |_, x, y| {
                let cell = coords_to_cell(x, y, a.width() as f64, a.height() as f64);
                if h.get() != cell {
                    h.set(cell);
                    a.queue_draw();
                }
            });
        }
        {
            let h = Rc::clone(&hovered);
            let a = area.clone();
            motion.connect_leave(move |_| {
                if h.get().is_some() {
                    h.set(None);
                    a.queue_draw();
                }
            });
        }
        area.add_controller(motion);

        let on_change = Rc::new(on_change);
        let paint_value = Rc::new(Cell::new(true));
        let drag_origin = Rc::new(Cell::new((0.0f64, 0.0f64)));

        // Left-click drag painting (saves on drag_end to avoid disk write per pixel)
        let drag = GestureDrag::new();
        drag.set_button(1);
        {
            let m = Rc::clone(&matrix);
            let a = area.clone();
            let cb = Rc::clone(&on_change);
            let pv = Rc::clone(&paint_value);
            let orig = Rc::clone(&drag_origin);
            drag.connect_drag_begin(move |_, x, y| {
                orig.set((x, y));
                if let Some((r, c)) = coords_to_cell(x, y, a.width() as f64, a.height() as f64) {
                    let mut grid = m.borrow_mut();
                    let next_val = !grid[r][c];
                    pv.set(next_val);
                    grid[r][c] = next_val;
                    cb(&grid, false);
                    a.queue_draw();
                }
            });
        }
        {
            let m = Rc::clone(&matrix);
            let a = area.clone();
            let cb = Rc::clone(&on_change);
            let pv = Rc::clone(&paint_value);
            let orig = Rc::clone(&drag_origin);
            drag.connect_drag_update(move |_, dx, dy| {
                let (ox, oy) = orig.get();
                if let Some((r, c)) =
                    coords_to_cell(ox + dx, oy + dy, a.width() as f64, a.height() as f64)
                {
                    let mut grid = m.borrow_mut();
                    let val = pv.get();
                    if grid[r][c] != val {
                        grid[r][c] = val;
                        cb(&grid, false);
                        a.queue_draw();
                    }
                }
            });
        }
        {
            let m = Rc::clone(&matrix);
            let cb = Rc::clone(&on_change);
            drag.connect_drag_end(move |_, _, _| {
                cb(&m.borrow(), true);
            });
        }
        area.add_controller(drag);

        // Right-click drag erasing
        let rdrag = GestureDrag::new();
        rdrag.set_button(3);
        let r_origin = Rc::new(Cell::new((0.0f64, 0.0f64)));
        {
            let m = Rc::clone(&matrix);
            let a = area.clone();
            let cb = Rc::clone(&on_change);
            let orig = Rc::clone(&r_origin);
            rdrag.connect_drag_begin(move |_, x, y| {
                orig.set((x, y));
                if let Some((r, c)) = coords_to_cell(x, y, a.width() as f64, a.height() as f64) {
                    let mut grid = m.borrow_mut();
                    if grid[r][c] {
                        grid[r][c] = false;
                        cb(&grid, false);
                        a.queue_draw();
                    }
                }
            });
        }
        {
            let m = Rc::clone(&matrix);
            let a = area.clone();
            let cb = Rc::clone(&on_change);
            let orig = Rc::clone(&r_origin);
            rdrag.connect_drag_update(move |_, dx, dy| {
                let (ox, oy) = orig.get();
                if let Some((r, c)) =
                    coords_to_cell(ox + dx, oy + dy, a.width() as f64, a.height() as f64)
                {
                    let mut grid = m.borrow_mut();
                    if grid[r][c] {
                        grid[r][c] = false;
                        cb(&grid, false);
                        a.queue_draw();
                    }
                }
            });
        }
        {
            let m = Rc::clone(&matrix);
            let cb = Rc::clone(&on_change);
            rdrag.connect_drag_end(move |_, _, _| {
                cb(&m.borrow(), true);
            });
        }
        area.add_controller(rdrag);

        Self { area, matrix }
    }

    pub fn set_matrix(&self, next: Matrix14) {
        *self.matrix.borrow_mut() = next;
        self.area.queue_draw();
    }
}

fn coords_to_cell(x: f64, y: f64, width: f64, height: f64) -> Option<(usize, usize)> {
    let size = width.min(height);
    let pad = size * 0.08;
    let inner = size - pad * 2.0;
    let ox = (width - size) * 0.5 + pad;
    let oy = (height - size) * 0.5 + pad;
    let rx = x - ox;
    let ry = y - oy;
    if rx < 0.0 || ry < 0.0 || rx >= inner || ry >= inner {
        return None;
    }
    let cell = inner / 14.0;
    let col = (rx / cell).floor() as usize;
    let row = (ry / cell).floor() as usize;
    if row < 14 && col < 14 {
        Some((row, col))
    } else {
        None
    }
}

pub fn rounded_rect(cr: &cairo::Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    let pi = std::f64::consts::PI;
    cr.new_sub_path();
    cr.arc(x + w - r, y + r, r, -pi / 2.0, 0.0);
    cr.arc(x + w - r, y + h - r, r, 0.0, pi / 2.0);
    cr.arc(x + r, y + h - r, r, pi / 2.0, pi);
    cr.arc(x + r, y + r, r, pi, 3.0 * pi / 2.0);
    cr.close_path();
}

fn draw_led_matrix(
    cr: &cairo::Context,
    width: f64,
    height: f64,
    matrix: &Matrix14,
    show_grid: bool,
    hovered: Option<(usize, usize)>,
) {
    let size = width.min(height);
    let x0 = (width - size) * 0.5;
    let y0 = (height - size) * 0.5;

    // Outer waterblock housing bezel
    rounded_rect(cr, x0 + 1.0, y0 + 1.0, size - 2.0, size - 2.0, size * 0.09);
    cr.set_source_rgb(0.047, 0.063, 0.090);
    let _ = cr.fill_preserve();
    cr.set_source_rgba(0.18, 0.24, 0.34, 0.85);
    cr.set_line_width(1.5);
    let _ = cr.stroke();

    // Inner recessed dark acrylic window
    let pad = size * 0.08;
    let inner = size - pad * 2.0;
    let ix = x0 + pad;
    let iy = y0 + pad;

    rounded_rect(cr, ix - 4.0, iy - 4.0, inner + 8.0, inner + 8.0, size * 0.045);
    cr.set_source_rgb(0.025, 0.032, 0.046);
    let _ = cr.fill_preserve();
    cr.set_source_rgba(0.06, 0.72, 0.50, 0.22);
    cr.set_line_width(1.0);
    let _ = cr.stroke();

    let cell = inner / 14.0;

    if show_grid {
        cr.set_source_rgba(1.0, 1.0, 1.0, 0.045);
        cr.set_line_width(0.8);
        for i in 1..14 {
            let p = i as f64 * cell;
            cr.move_to(ix + p, iy);
            cr.line_to(ix + p, iy + inner);
            cr.move_to(ix, iy + p);
            cr.line_to(ix + inner, iy + p);
        }
        let _ = cr.stroke();
    }

    let led_radius = cell * 0.33;

    for row in 0..14 {
        for col in 0..14 {
            let cx = ix + (col as f64 + 0.5) * cell;
            let cy = iy + (row as f64 + 0.5) * cell;
            if matrix[row][col] {
                cr.arc(cx, cy, led_radius * 1.75, 0.0, std::f64::consts::TAU);
                cr.set_source_rgba(0.063, 0.725, 0.506, 0.26);
                let _ = cr.fill();

                cr.arc(cx, cy, led_radius, 0.0, std::f64::consts::TAU);
                cr.set_source_rgb(0.204, 0.827, 0.600);
                let _ = cr.fill();

                cr.arc(cx, cy, led_radius * 0.45, 0.0, std::f64::consts::TAU);
                cr.set_source_rgba(0.85, 0.99, 0.94, 0.92);
                let _ = cr.fill();
            } else {
                cr.arc(cx, cy, led_radius * 0.82, 0.0, std::f64::consts::TAU);
                cr.set_source_rgb(0.085, 0.112, 0.158);
                let _ = cr.fill();
            }

            if hovered == Some((row, col)) {
                cr.arc(cx, cy, cell * 0.44, 0.0, std::f64::consts::TAU);
                cr.set_source_rgba(0.204, 0.827, 0.600, 0.65);
                cr.set_line_width(1.2);
                let _ = cr.stroke();
            }
        }
    }
}
