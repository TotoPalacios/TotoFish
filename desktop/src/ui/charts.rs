use egui::{Align2, Color32, CornerRadius, FontId, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};

use crate::analysis::scoring::eval_to_win_pct;
use crate::chess_util::format_eval;
use crate::models::{ClockBucketRow, MoveReview, WoodpeckerGroup};
use crate::ui::theme::{grade_meta, ACCENT_RED, BG_CHART, BORDER_SUBTLE, GREEN, TEXT_MUTED, TEXT_PRIMARY, TEXT_SECONDARY};

pub fn render_eval_chart(ui: &mut Ui, moves: &[MoveReview], current_ply: usize) -> Option<usize> {
    if moves.is_empty() {
        return None;
    }
    let desired = Vec2::new(ui.available_width().max(180.0), 76.0);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click_and_drag());
    let painter = ui.painter_at(rect);

    painter.rect(
        rect,
        CornerRadius::same(5),
        BG_CHART,
        Stroke::new(1.0, BORDER_SUBTLE),
        StrokeKind::Inside,
    );

    let pad_y = 5.0;
    let total_pts = moves.len() + 1;
    let max_ply = moves.len().max(1) as f32;
    let x_for = |ply: usize| rect.left() + (ply as f32 / max_ply) * rect.width();
    let y_for = |pct: f64| {
        rect.top()
            + pad_y
            + ((100.0 - pct.clamp(0.0, 100.0)) / 100.0) as f32 * (rect.height() - pad_y * 2.0)
    };

    // dashed center equality line
    let mid_y = y_for(50.0);
    let mut dash_x = rect.left();
    while dash_x < rect.right() {
        let end_x = (dash_x + 4.0).min(rect.right());
        painter.line_segment(
            [Pos2::new(dash_x, mid_y), Pos2::new(end_x, mid_y)],
            Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 28)),
        );
        dash_x += 8.0;
    }

    let start_pct = eval_to_win_pct(moves[0].eval_before_cp, moves[0].mate_before);
    let mut pts: Vec<Pos2> = Vec::with_capacity(total_pts);
    pts.push(Pos2::new(x_for(0), y_for(start_pct)));
    for m in moves {
        let pct = eval_to_win_pct(m.eval_after_cp, m.mate_after);
        pts.push(Pos2::new(x_for(m.ply), y_for(pct)));
    }

    // subtle vertical slices to shade area under white advantage curve
    let base_y = rect.bottom() - pad_y;
    let area_color = Color32::from_rgba_unmultiplied(220, 227, 234, 42);
    for w in pts.windows(2) {
        let poly = vec![w[0], w[1], Pos2::new(w[1].x, base_y), Pos2::new(w[0].x, base_y)];
        painter.add(egui::Shape::convex_polygon(poly, area_color, Stroke::NONE));
    }

    painter.add(egui::Shape::line(
        pts.clone(),
        Stroke::new(1.5, Color32::from_rgb(0xDC, 0xE3, 0xEA)),
    ));

    for m in moves {
        if matches!(m.classification.as_str(), "blunder" | "brilliant" | "missed_win") {
            let meta = grade_meta(&m.classification);
            let p = pts[m.ply.min(pts.len() - 1)];
            painter.circle(
                p,
                3.2,
                meta.color,
                Stroke::new(1.0, Color32::from_rgb(0x0D, 0x11, 0x17)),
            );
        }
    }

    let clamped = current_ply.min(moves.len());
    let cursor_x = x_for(clamped);
    painter.line_segment(
        [Pos2::new(cursor_x, rect.top()), Pos2::new(cursor_x, rect.bottom())],
        Stroke::new(1.6, ACCENT_RED),
    );

    if let Some(hover_pos) = resp.hover_pos() {
        let ratio = ((hover_pos.x - rect.left()) / rect.width().max(1.0)).clamp(0.0, 1.0);
        let hply = (ratio * max_ply).round() as usize;
        let tip = if hply == 0 {
            "Start".to_string()
        } else if let Some(m) = moves.get(hply - 1) {
            let sep = if m.color == "white" { "." } else { "..." };
            format!(
                "{}{} {} ({})",
                m.move_number,
                sep,
                m.san,
                format_eval(m.eval_after_cp, m.mate_after)
            )
        } else {
            String::new()
        };
        if !tip.is_empty() {
            resp.clone().on_hover_text_at_pointer(tip);
        }
    }

    if (resp.clicked() || resp.dragged()) && rect.width() > 0.0 {
        if let Some(pos) = resp.interact_pointer_pos() {
            let ratio = ((pos.x - rect.left()) / rect.width()).clamp(0.0, 1.0);
            return Some((ratio * max_ply).round() as usize);
        }
    }
    None
}

pub fn render_wdl_bar(ui: &mut Ui, white: u64, draws: u64, black: u64, height: f32) {
    let total = (white + draws + black).max(1) as f32;
    let desired = Vec2::new(ui.available_width().max(60.0), height);
    let (rect, _) = ui.allocate_exact_size(desired, Sense::hover());
    let painter = ui.painter_at(rect);

    let wf = white as f32 / total;
    let df = draws as f32 / total;
    let bf = black as f32 / total;
    let w_end = rect.left() + rect.width() * wf;
    let d_end = w_end + rect.width() * df;

    painter.rect_filled(rect, CornerRadius::same(3), Color32::from_rgb(0x28, 0x30, 0x3A));
    if white > 0 {
        let r = Rect::from_min_max(rect.min, Pos2::new(w_end, rect.bottom()));
        painter.rect_filled(r, CornerRadius::ZERO, Color32::from_rgb(0xDC, 0xE3, 0xEA));
        if wf >= 0.18 {
            painter.text(
                r.center(),
                Align2::CENTER_CENTER,
                format!("{}%", (wf * 100.0).round() as u32),
                FontId::proportional(10.0),
                Color32::from_rgb(0x0D, 0x11, 0x17),
            );
        }
    }
    if draws > 0 {
        let r = Rect::from_min_max(Pos2::new(w_end, rect.top()), Pos2::new(d_end, rect.bottom()));
        painter.rect_filled(r, CornerRadius::ZERO, Color32::from_rgb(0x6E, 0x77, 0x81));
        if df >= 0.18 {
            painter.text(
                r.center(),
                Align2::CENTER_CENTER,
                format!("{}%", (df * 100.0).round() as u32),
                FontId::proportional(10.0),
                TEXT_PRIMARY,
            );
        }
    }
    if black > 0 {
        let r = Rect::from_min_max(Pos2::new(d_end, rect.top()), rect.max);
        painter.rect_filled(r, CornerRadius::ZERO, Color32::from_rgb(0x22, 0x27, 0x2E));
        if bf >= 0.18 {
            painter.text(
                r.center(),
                Align2::CENTER_CENTER,
                format!("{}%", (bf * 100.0).round() as u32),
                FontId::proportional(10.0),
                TEXT_PRIMARY,
            );
        }
    }
    painter.rect_stroke(
        rect,
        CornerRadius::same(3),
        Stroke::new(1.0, BORDER_SUBTLE),
        StrokeKind::Inside,
    );
}

pub fn render_blunder_bars(ui: &mut Ui, buckets: &[ClockBucketRow]) {
    let max_rate = buckets
        .iter()
        .map(|b| b.blunder_rate_pct)
        .fold(10.0_f64, f64::max);

    for b in buckets {
        ui.horizontal(|ui| {
            ui.add_sized(
                [56.0, 18.0],
                egui::Label::new(egui::RichText::new(&b.label).color(TEXT_SECONDARY).size(11.5)),
            );
            let bar_w = (ui.available_width() - 92.0).max(60.0);
            let (rect, _) = ui.allocate_exact_size(Vec2::new(bar_w, 14.0), Sense::hover());
            let painter = ui.painter_at(rect);
            painter.rect_filled(rect, CornerRadius::same(3), BG_CHART);
            let frac = (b.blunder_rate_pct / max_rate).clamp(0.0, 1.0) as f32;
            if frac > 0.0 {
                let fill_rect = Rect::from_min_size(rect.min, Vec2::new(rect.width() * frac, rect.height()));
                let color = if b.blunder_rate_pct >= 12.0 {
                    ACCENT_RED
                } else if b.blunder_rate_pct >= 6.0 {
                    Color32::from_rgb(0xFB, 0x92, 0x3C)
                } else {
                    Color32::from_rgb(0x58, 0xA6, 0xFF)
                };
                painter.rect_filled(fill_rect, CornerRadius::same(3), color);
            }
            ui.label(
                egui::RichText::new(format!("{:.1}% ({})", b.blunder_rate_pct, b.moves))
                    .monospace()
                    .color(if b.moves > 0 { TEXT_PRIMARY } else { TEXT_MUTED })
                    .size(11.0),
            );
        });
    }
}

pub fn render_woodpecker_chart(ui: &mut Ui, group: &WoodpeckerGroup) {
    if group.cycles.len() < 2 {
        return;
    }
    let desired = Vec2::new(ui.available_width().max(180.0), 86.0);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::hover());
    let painter = ui.painter_at(rect);

    painter.rect(
        rect,
        CornerRadius::same(5),
        BG_CHART,
        Stroke::new(1.0, BORDER_SUBTLE),
        StrokeKind::Inside,
    );

    let pad = 16.0;
    let inner_w = (rect.width() - pad * 2.0).max(1.0);
    let inner_h = (rect.height() - pad * 2.0).max(1.0);
    let count = group.cycles.len();
    let step = inner_w / (count - 1).max(1) as f32;

    let mut pts = Vec::with_capacity(count);
    for (i, c) in group.cycles.iter().enumerate() {
        let x = rect.left() + pad + i as f32 * step;
        let acc = c.accuracy_pct.clamp(0.0, 100.0) as f32 / 100.0;
        let y = rect.bottom() - pad - acc * inner_h;
        pts.push(Pos2::new(x, y));
    }

    painter.add(egui::Shape::line(pts.clone(), Stroke::new(2.0, GREEN)));
    let mut hover_tip = None;
    for (i, (c, p)) in group.cycles.iter().zip(pts.iter()).enumerate() {
        painter.circle(
            *p,
            3.8,
            GREEN,
            Stroke::new(1.2, Color32::from_rgb(0x0D, 0x11, 0x17)),
        );
        if let Some(hp) = resp.hover_pos() {
            if hp.distance(*p) < 12.0 {
                hover_tip = Some(format!(
                    "Cycle {}: {:.0}% ({:.1}s/puzzle)",
                    c.cycle_number, c.accuracy_pct, c.sec_per_puzzle
                ));
            }
        }
        let _ = i;
    }
    if let Some(tip) = hover_tip {
        resp.on_hover_text_at_pointer(tip);
    }
}
