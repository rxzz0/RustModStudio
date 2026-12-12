use crate::theme::Colors;
use eframe::egui::{self, RichText, Ui};
use std::collections::BTreeSet;
use std::ops::Range;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Severity {
    Critical,
    Error,
    Warning,
}

impl Severity {
    fn classify(line: &str) -> Option<Self> {
        let line = line.trim_start();
        if line.starts_with("Critical:") || line.starts_with("Critical Error:") {
            Some(Self::Critical)
        } else if line.starts_with("Error:") {
            Some(Self::Error)
        } else if line.starts_with("Warning:") {
            Some(Self::Warning)
        } else {
            None
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Critical => "Critical Errors",
            Self::Error => "Errors",
            Self::Warning => "Warnings",
        }
    }
}

#[derive(Default)]
pub struct LogPanel {
    severity: Option<Severity>,
    output: LogLines,
    diagnostics: [LogLines; 3],
}

impl LogPanel {
    pub fn clear(&mut self) {
        self.output.clear();
        for entries in &mut self.diagnostics {
            entries.clear();
        }
        self.severity = None;
    }

    pub fn has_critical_errors(&self) -> bool {
        !self.diagnostics[Severity::Critical as usize]
            .lines
            .is_empty()
    }

    pub fn is_empty(&self) -> bool {
        self.output.lines.is_empty()
    }

    pub fn push(&mut self, line: String) {
        if let Some(severity) = Severity::classify(&line) {
            self.diagnostics[severity as usize].push(line.clone());
        }
        self.output.push(line);
    }

    pub fn load(&mut self, log: &str) {
        self.clear();
        for line in log.lines() {
            if let Some(severity) = Severity::classify(line) {
                self.diagnostics[severity as usize].lines.push(line.into());
            }
            self.output.lines.push(line.into());
        }
    }

    pub fn show_live_output(&mut self, ui: &mut Ui, colors: Colors, idle: bool) {
        if colors.red_alert() && idle && self.is_empty() {
            self.output.show(ui, colors, true, false);
        } else {
            self.show_output(ui, colors, true);
        }
    }

    pub fn show_output(&mut self, ui: &mut Ui, colors: Colors, live: bool) {
        egui::Frame::new()
            .fill(ui.visuals().extreme_bg_color)
            .stroke(egui::Stroke::new(1.0_f32, colors.border))
            .inner_margin(if colors.red_alert() { 3 } else { 1 })
            .show(ui, |ui| {
                ui.set_min_size(ui.available_size());
                self.output.show(ui, colors, live, false);
            });
    }

    pub fn show_errors(&mut self, ui: &mut Ui, colors: Colors, live: bool) {
        egui::Frame::new()
            .fill(if colors.red_alert() {
                colors.surface
            } else if ui.visuals().dark_mode {
                ui.visuals().extreme_bg_color
            } else {
                egui::Color32::WHITE
            })
            .stroke(egui::Stroke::new(1.0_f32, colors.border))
            .inner_margin(5)
            .show(ui, |ui| self.show_error_tree(ui, colors, live));
    }

    fn show_error_tree(&mut self, ui: &mut Ui, colors: Colors, live: bool) {
        ui.set_min_size(ui.available_size());
        for (level, icon, color) in [
            (Severity::Critical, "✖", colors.accent),
            (Severity::Error, "⚠", ui.visuals().warn_fg_color),
            (Severity::Warning, "ℹ", colors.signal),
        ] {
            let row = |ui: &mut Ui| {
                let symbol = RichText::new(icon).color(color);
                if colors.red_alert() {
                    ui.spacing_mut().item_spacing.x = 3.0;
                    ui.spacing_mut().button_padding.x = 5.0;
                    ui.add_sized([18.0, ui.available_height()], egui::Label::new(symbol));
                } else {
                    ui.label(symbol);
                }
                if ui
                    .selectable_label(
                        self.severity == Some(level),
                        format!(
                            "{} ({})",
                            level.label(),
                            self.diagnostics[level as usize].lines.len()
                        ),
                    )
                    .clicked()
                {
                    self.severity = if self.severity == Some(level) {
                        None
                    } else {
                        Some(level)
                    };
                }
            };
            if colors.red_alert() {
                let height = ui.spacing().interact_size.y.max(
                    ui.text_style_height(&egui::TextStyle::Button)
                        + 2.0 * ui.spacing().button_padding.y,
                );
                ui.allocate_ui_with_layout(
                    egui::vec2(ui.available_width(), height),
                    egui::Layout::left_to_right(egui::Align::Center),
                    row,
                );
            } else {
                ui.horizontal(row);
            }
            if self.severity == Some(level) {
                ui.indent(level as usize, |ui| {
                    ui.set_max_height((ui.available_height() - 42.0).max(56.0));
                    self.diagnostics[level as usize].show(ui, colors, live, true);
                });
            }
        }
    }
}

#[derive(Default)]
struct LogLines {
    lines: Vec<String>,
    matches: Vec<(usize, Range<usize>)>,
    current: usize,
    query: String,
    changed: bool,
    width: Option<LogWidth>,
    steps: Vec<(usize, Option<usize>)>,
    indexed_lines: usize,
    folded: BTreeSet<usize>,
}

struct LogWidth {
    font: egui::FontId,
    pixels_per_point: f32,
    measured_lines: usize,
    widest: f32,
}

impl LogLines {
    fn clear(&mut self) {
        self.lines.clear();
        self.changed = true;
        self.current = 0;
        self.width = None;
        self.steps.clear();
        self.indexed_lines = 0;
        self.folded.clear();
    }

    fn push(&mut self, line: String) {
        self.lines.push(line);
        self.changed = true;
    }

    fn index_steps(&mut self) {
        for (row, line) in self.lines.iter().enumerate().skip(self.indexed_lines) {
            let heading = is_step_heading(line);
            let timing = line.starts_with("Step time taken:");
            if (heading
                || timing
                || [
                    "Build Completed",
                    "Build cancelled",
                    "Build time taken:",
                    "Output:",
                    "Critical:",
                ]
                .iter()
                .any(|prefix| line.starts_with(prefix)))
                && let Some((_, end @ None)) = self.steps.last_mut()
            {
                *end = Some(row + usize::from(timing));
            }
            if heading {
                self.steps.push((row, None));
            }
        }
        self.indexed_lines = self.lines.len();
    }

    fn hidden_rows(&self) -> Vec<Range<usize>> {
        self.steps
            .iter()
            .filter(|(heading, _)| self.folded.contains(heading))
            .map(|(heading, end)| heading + 1..end.unwrap_or(self.lines.len()))
            .collect()
    }

    fn content_width(&mut self, ui: &Ui, font: &egui::FontId, red_alert: bool) -> f32 {
        let pixels_per_point = ui.ctx().pixels_per_point();
        if self
            .width
            .as_ref()
            .is_none_or(|width| width.font != *font || width.pixels_per_point != pixels_per_point)
        {
            self.width = Some(LogWidth {
                font: font.clone(),
                pixels_per_point,
                measured_lines: 0,
                widest: 0.0,
            });
        }
        let width = self.width.as_mut().unwrap();
        let mut bold = font.clone();
        bold.family = crate::theme::log_family(red_alert, true);
        ui.fonts_mut(|fonts| {
            for line in &self.lines[width.measured_lines..] {
                let font = if bold_log_line(line) { &bold } else { font };
                let galley = fonts.layout_no_wrap(line.clone(), font.clone(), egui::Color32::WHITE);
                width.widest = width.widest.max(galley.size().x);
            }
        });
        width.measured_lines = self.lines.len();
        width.widest.ceil()
    }

    fn show(&mut self, ui: &mut Ui, colors: Colors, live: bool, diagnostics: bool) {
        let focus_find =
            ui.input_mut(|input| input.consume_key(egui::Modifiers::COMMAND, egui::Key::F));
        let mut jump = false;
        ui.horizontal(|ui| {
            let arrow_width = 26.0;
            let spacing = ui.spacing().item_spacing.x;
            let count_width = if self.query.is_empty() {
                0.0
            } else {
                let digits = self.matches.len().max(1).ilog10() as usize + 1;
                let widest = "8".repeat(digits);
                ui.fonts_mut(|fonts| {
                    fonts
                        .layout_no_wrap(
                            format!("{widest}/{widest}"),
                            egui::TextStyle::Body.resolve(ui.style()),
                            ui.visuals().text_color(),
                        )
                        .size()
                        .x
                        .ceil()
                }) + spacing
            };
            let input_width = ui.available_width() - 2.0 * (arrow_width + spacing) - count_width;
            let margin = egui::Margin::symmetric(4, 2);
            let response = ui.add(
                egui::TextEdit::singleline(&mut self.query)
                    .hint_text("Search...")
                    .margin(margin)
                    .desired_width((input_width - margin.sum().x).max(0.0)),
            );
            if focus_find {
                response.request_focus();
            }
            if response.changed() {
                self.current = 0;
                jump = !self.query.is_empty();
            }
            if response.changed() || self.changed {
                self.matches.clear();
                if !self.query.is_empty() {
                    let query = self.query.to_lowercase();
                    for (row, line) in self.lines.iter().enumerate() {
                        self.matches.extend(
                            find_ranges(line, &query)
                                .into_iter()
                                .map(|range| (row, range)),
                        );
                    }
                }
                self.current = self.current.min(self.matches.len().saturating_sub(1));
                self.changed = false;
                ui.ctx().request_repaint();
            }

            let count = self.matches.len();
            let previous = match_arrow(ui, arrow_width, count > 0, true);
            let next = match_arrow(ui, arrow_width, count > 0, false);
            let enter =
                response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
            if enter {
                response.request_focus();
            }
            if count > 0 && (previous || next || enter) {
                let backward = previous || (enter && ui.input(|input| input.modifiers.shift));
                self.current = if backward {
                    (self.current + count - 1) % count
                } else {
                    (self.current + 1) % count
                };
                jump = true;
            }
            if count_width > 0.0 && !self.query.is_empty() {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add(
                        egui::Label::new(format!(
                            "{}/{count}",
                            if count == 0 { 0 } else { self.current + 1 }
                        ))
                        .truncate(),
                    );
                });
            }
        });
        ui.separator();

        if self.lines.is_empty() {
            if diagnostics {
                ui.label(RichText::new("No messages in this category.").color(colors.muted));
            }
            return;
        }

        if !diagnostics {
            self.index_steps();
        }
        let target = self
            .matches
            .get(self.current)
            .filter(|_| jump)
            .map(|(row, _)| *row);
        if let Some(row) = target
            && let Some((heading, end)) =
                self.steps.iter().rev().find(|(heading, _)| *heading < row)
            && row < end.unwrap_or(self.lines.len())
        {
            self.folded.remove(heading);
        }
        let hidden = self.hidden_rows();
        let visible_count = self.lines.len() - hidden.iter().map(Range::len).sum::<usize>();
        let mut font = egui::TextStyle::Monospace.resolve(ui.style());
        font.family = crate::theme::log_family(colors.red_alert(), false);
        let mut content_width = self.content_width(ui, &font, colors.red_alert());
        if !self.steps.is_empty() {
            content_width += font.size * 2.0;
        }
        let line_height = ui.fonts_mut(|fonts| fonts.row_height(&font));
        let arrow_y_offset = if colors.red_alert() && !self.steps.is_empty() {
            ui.fonts_mut(|fonts| {
                // Align to the visible capital in "Step", which sits above the line's center.
                let capital = fonts.layout_no_wrap("S".into(), font.clone(), egui::Color32::WHITE);
                capital.mesh_bounds.center().y - capital.rect.center().y
            })
        } else {
            0.0
        };
        ui.scope(|ui| {
            ui.set_clip_rect(ui.clip_rect().intersect(ui.max_rect()));
            ui.visuals_mut().clip_rect_margin = 0.0;
            let dark = ui.visuals().dark_mode;
            let visuals = ui.visuals_mut();
            visuals.extreme_bg_color = egui::Color32::from_gray(if dark { 42 } else { 229 });
            visuals.widgets.inactive.fg_stroke.color =
                egui::Color32::from_gray(if dark { 154 } else { 105 });
            let style = &mut ui.spacing_mut().scroll;
            *style = egui::style::ScrollStyle::solid();
            style.bar_width = 9.0;
            style.foreground_color = true;
            ui.spacing_mut().item_spacing.y = if colors.red_alert() { 2.0 } else { 0.0 };
            let mut scroll = egui::ScrollArea::both()
                .id_salt(if live { "live log" } else { "saved log" })
                .min_scrolled_height(0.0)
                .min_scrolled_width(0.0)
                .auto_shrink([false, false])
                .stick_to_bottom(live && self.query.is_empty());
            if let Some(row) = target {
                let row = row
                    - hidden
                        .iter()
                        .take_while(|range| range.end <= row)
                        .map(Range::len)
                        .sum::<usize>();
                scroll = scroll.vertical_scroll_offset(
                    row.saturating_sub(2) as f32 * (line_height + ui.spacing().item_spacing.y),
                );
            }
            scroll.show_rows(ui, line_height, visible_count, |ui, rows| {
                // Virtualized rows alone only report the width of the current viewport.
                ui.set_min_width(content_width);
                let heading_indent = if colors.red_alert() { "  " } else { "    " };
                for mut row in rows {
                    for range in &hidden {
                        if row < range.start {
                            break;
                        }
                        row += range.len();
                    }
                    let line = &self.lines[row];
                    let heading = !diagnostics && is_step_heading(line);
                    let prefix = if heading { heading_indent } else { "" };
                    let color = line_color(ui, colors, line);
                    let arrow = heading.then_some((color, arrow_y_offset));
                    let mut font = font.clone();
                    if bold_log_line(line) {
                        font.family = crate::theme::log_family(colors.red_alert(), true);
                    }
                    let first = self.matches.partition_point(|(index, _)| *index < row);
                    let last = self.matches.partition_point(|(index, _)| *index <= row);
                    if first == last {
                        let text = RichText::new(if line.is_empty() {
                            " ".into()
                        } else {
                            format!("{prefix}{line}")
                        })
                        .font(font)
                        .color(color);
                        show_log_label(ui, egui::Label::new(text), arrow, row, &mut self.folded);
                        continue;
                    }
                    let mut job = egui::text::LayoutJob::default();
                    let normal = egui::TextFormat {
                        font_id: font,
                        color,
                        ..Default::default()
                    };
                    let mut end = 0;
                    job.append(prefix, 0.0, normal.clone());
                    for index in first..last {
                        let (_, range) = &self.matches[index];
                        job.append(&line[end..range.start], 0.0, normal.clone());
                        job.append(
                            &line[range.clone()],
                            0.0,
                            egui::TextFormat {
                                color: egui::Color32::BLACK,
                                background: if index == self.current {
                                    egui::Color32::from_rgb(255, 170, 45)
                                } else {
                                    egui::Color32::from_rgb(255, 236, 70)
                                },
                                ..normal.clone()
                            },
                        );
                        end = range.end;
                    }
                    job.append(&line[end..], 0.0, normal);
                    let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
                    let response = show_log_label(
                        ui,
                        egui::Label::new(galley.clone()),
                        arrow,
                        row,
                        &mut self.folded,
                    );
                    if jump && (first..last).contains(&self.current) {
                        let range = &self.matches[self.current].1;
                        let offset = prefix.chars().count();
                        let start =
                            egui::text::CCursor::new(offset + line[..range.start].chars().count());
                        let end =
                            egui::text::CCursor::new(offset + line[..range.end].chars().count());
                        let highlight = galley
                            .pos_from_cursor(start)
                            .union(galley.pos_from_cursor(end));
                        ui.scroll_to_rect(highlight.translate(response.rect.min.to_vec2()), None);
                    }
                }
            });
        });
    }
}

fn match_arrow(ui: &mut Ui, width: f32, enabled: bool, previous: bool) -> bool {
    let label = if previous {
        "Previous match"
    } else {
        "Next match"
    };
    let response = ui
        .add_enabled(
            enabled,
            egui::Button::new("").min_size(egui::vec2(width, 0.0)),
        )
        .on_hover_text(label);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, label));
    let center = response.rect.center();
    let direction = if previous { -1.0 } else { 1.0 };
    let tip = center + egui::vec2(0.0, direction * 4.0);
    let stroke = ui.style().interact(&response).fg_stroke;
    let painter = ui.painter_at(response.rect);
    painter.line_segment([center - egui::vec2(0.0, direction * 4.0), tip], stroke);
    for x in [-3.5, 3.5] {
        painter.line_segment([tip, center + egui::vec2(x, 0.0)], stroke);
    }
    response.clicked()
}

fn is_step_heading(line: &str) -> bool {
    line.strip_prefix("Step ")
        .and_then(|text| text.split_once(':'))
        .is_some_and(|(number, _)| {
            !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit())
        })
}

fn show_log_label(
    ui: &mut Ui,
    label: egui::Label,
    arrow: Option<(egui::Color32, f32)>,
    row: usize,
    folded: &mut BTreeSet<usize>,
) -> egui::Response {
    let Some((color, y_offset)) = arrow else {
        return ui.add(label.extend());
    };
    let response = ui.add(label.selectable(false).sense(egui::Sense::click()).extend());
    if response.clicked() && !folded.remove(&row) {
        folded.insert(row);
    }
    if response.clicked() {
        ui.ctx().request_repaint();
    }
    let size = response.rect.height() * 0.19;
    let origin = response.rect.left_center() + egui::vec2(size * 1.4, y_offset);
    let points = if folded.contains(&row) {
        [(-0.65, -1.0), (0.65, 0.0), (-0.65, 1.0)]
    } else {
        [(-1.0, -0.65), (0.0, 0.65), (1.0, -0.65)]
    };
    ui.painter().add(egui::Shape::line(
        points
            .map(|(x, y)| origin + egui::vec2(x, y) * size)
            .to_vec(),
        egui::Stroke::new(1.25_f32, color),
    ));
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn bold_log_line(line: &str) -> bool {
    line.starts_with("Build time taken:")
}

fn line_color(ui: &Ui, colors: Colors, line: &str) -> egui::Color32 {
    if line.starts_with("Step time taken:") || line.starts_with("Build Completed") {
        return colors.success;
    }
    if is_step_heading(line) {
        return if ui.visuals().dark_mode {
            egui::Color32::from_rgb(123, 194, 255)
        } else {
            egui::Color32::from_rgb(0, 83, 163)
        };
    }
    match Severity::classify(line) {
        Some(Severity::Critical | Severity::Error) => colors.accent,
        Some(Severity::Warning) => ui.visuals().warn_fg_color,
        None => ui.visuals().text_color(),
    }
}

fn find_ranges(line: &str, query: &str) -> Vec<Range<usize>> {
    let lowercase = line.to_lowercase();
    if line.is_ascii() {
        return lowercase
            .match_indices(query)
            .map(|(start, hit)| start..start + hit.len())
            .collect();
    }
    // Case conversion can change the byte length of a character.
    let mut boundaries = Vec::new();
    let mut offset = 0;
    for (original, character) in line.char_indices() {
        boundaries.push((offset, original));
        offset += character.to_lowercase().map(char::len_utf8).sum::<usize>();
    }
    boundaries.push((offset, line.len()));
    let mut ranges: Vec<Range<usize>> = Vec::new();
    for (start, hit) in lowercase.match_indices(query) {
        let first = boundaries.partition_point(|(offset, _)| *offset <= start) - 1;
        let last = boundaries.partition_point(|(offset, _)| *offset < start + hit.len());
        let range = boundaries[first].1..boundaries[last].1;
        if ranges
            .last()
            .is_none_or(|previous| previous.end <= range.start)
        {
            ranges.push(range);
        }
    }
    ranges
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::StudioStyle;

    #[test]
    fn clicking_a_step_heading_hides_and_restores_its_rows() {
        let context = egui::Context::default();
        crate::theme::install_fonts(&context);
        let mut log = LogPanel::default();
        log.load("Step 4: Compiling AptUI XML\nFirst file\nStep time taken: 00:00:01.00");
        let colors = Colors::for_theme(egui::Theme::Light, StudioStyle::Default);
        let mut render = |events| {
            context.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(800.0, 400.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        log.show_output(ui, colors, false);
                    });
                },
            )
        };
        let output = render(Vec::new());
        let position = output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text().contains("Step 4:") => {
                    Some(text.pos + text.galley.rect.center().to_vec2())
                }
                _ => None,
            })
            .expect("step heading");
        let click = |pressed| egui::Event::PointerButton {
            pos: position,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let shows = |output: &egui::FullOutput, line| {
            output.shapes.iter().any(|shape| {
                matches!(&shape.shape, egui::Shape::Text(text) if text.galley.text() == line)
            })
        };
        let timing = "Step time taken: 00:00:01.00";
        assert!(shows(&output, "First file"));
        assert!(shows(&output, timing));
        render(vec![egui::Event::PointerMoved(position), click(true)]);
        render(vec![click(false)]);
        let collapsed = render(Vec::new());
        assert!(!shows(&collapsed, "First file"));
        assert!(!shows(&collapsed, timing));
        render(vec![click(true)]);
        render(vec![click(false)]);
        let expanded = render(Vec::new());
        assert!(shows(&expanded, "First file"));
        assert!(shows(&expanded, timing));
    }

    #[test]
    fn folded_steps_keep_headings_and_build_results_visible() {
        let mut log = LogPanel::default();
        log.load("Step 4: Compiling AptUI XML\nFirst file\nStep time taken: 00:00:01.00\nStep 5: Compiling global XML\nSecond file");
        log.output.index_steps();
        log.output.folded.extend([0, 3]);
        assert_eq!(log.output.hidden_rows(), [1..3, 4..5]);
        log.push("Next file".into());
        log.push("Build cancelled".into());
        log.output.index_steps();
        assert_eq!(log.output.hidden_rows(), [1..3, 4..6]);
        log.load("Step 4: Compiling AptUI XML\nFresh build");
        log.output.index_steps();
        assert!(log.output.hidden_rows().is_empty());
    }

    #[test]
    fn saved_log_width_includes_lines_outside_the_viewport_and_resets() {
        let context = egui::Context::default();
        let mut log = LogPanel::default();
        log.load(&format!(
            "{}{}",
            "short\n".repeat(1_000),
            "wide ".repeat(100)
        ));
        let _ = context.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let font = egui::TextStyle::Monospace.resolve(ui.style());
                let width = log.output.content_width(ui, &font, false);
                assert!(width > 1_000.0);
                assert_eq!(width, log.output.content_width(ui, &font, false));
                log.load("short");
                assert!(log.output.content_width(ui, &font, false) < 100.0);
            });
        });
    }

    #[test]
    fn keeps_beginning_of_large_live_logs() {
        let mut log = LogPanel::default();
        log.push("Warning: first diagnostic".into());
        for line in 0..15_000 {
            log.push(line.to_string());
        }
        assert_eq!(
            log.output.lines.first().unwrap(),
            "Warning: first diagnostic"
        );
        assert_eq!(log.output.lines.len(), 15_001);
    }

    #[test]
    fn finds_each_occurrence_in_the_original_line() {
        assert_eq!(find_ranges("Mod.xml MOD.XML", "mod"), vec![0..3, 8..11]);
        let line = "İstanbul Écho ÉCHO";
        let hits = find_ranges(line, "écho");
        assert_eq!(&line[hits[0].clone()], "Écho");
        assert_eq!(&line[hits[1].clone()], "ÉCHO");
    }
}
