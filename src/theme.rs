use eframe::egui::{
    self, Color32, CornerRadius, FontId, Frame, Pos2, Rect, RichText, Shape, Stroke, TextStyle,
    Theme, Ui, Visuals, pos2, vec2,
};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;

#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum StudioStyle {
    #[default]
    Default,
    RedAlert3,
}

impl StudioStyle {
    pub const OPTIONS: [(Self, &'static str); 2] =
        [(Self::Default, "Default"), (Self::RedAlert3, "Red Alert 3")];
}

#[derive(Clone, Copy)]
pub struct Colors {
    style: StudioStyle,
    pub background: Color32,
    pub surface: Color32,
    pub border: Color32,
    pub muted: Color32,
    pub accent: Color32,
    pub signal: Color32,
    pub success: Color32,
    pub panel_radius: u8,
}

impl Colors {
    pub fn for_theme(theme: Theme, style: StudioStyle) -> Self {
        let rgb = Color32::from_rgb;
        match (style, theme) {
            (StudioStyle::Default, Theme::Dark) => Self {
                style,
                background: rgb(36, 36, 36),
                surface: rgb(43, 43, 43),
                border: rgb(98, 98, 98),
                muted: rgb(188, 188, 188),
                accent: rgb(250, 116, 113),
                signal: rgb(83, 158, 232),
                success: rgb(138, 215, 144),
                panel_radius: 0,
            },
            (StudioStyle::Default, Theme::Light) => Self {
                style,
                background: rgb(240, 240, 240),
                surface: rgb(240, 240, 240),
                border: rgb(172, 172, 172),
                muted: rgb(68, 68, 68),
                accent: rgb(177, 24, 24),
                signal: rgb(0, 120, 215),
                success: rgb(0, 114, 0),
                panel_radius: 0,
            },
            (StudioStyle::RedAlert3, Theme::Dark) => Self {
                style,
                background: rgb(15, 18, 23),
                surface: rgb(37, 45, 54),
                border: rgb(87, 100, 113),
                muted: rgb(178, 191, 201),
                accent: rgb(255, 155, 123),
                signal: rgb(200, 46, 34),
                success: rgb(135, 215, 161),
                panel_radius: 0,
            },
            (StudioStyle::RedAlert3, Theme::Light) => Self {
                style,
                background: rgb(201, 211, 220),
                surface: rgb(246, 248, 249),
                border: rgb(132, 147, 161),
                muted: rgb(66, 77, 89),
                accent: rgb(133, 27, 35),
                signal: rgb(175, 37, 28),
                success: rgb(25, 103, 56),
                panel_radius: 0,
            },
        }
    }

    pub fn red_alert(self) -> bool {
        self.style == StudioStyle::RedAlert3
    }
}

pub fn install(context: &egui::Context, studio_style: StudioStyle) {
    for theme in [Theme::Light, Theme::Dark] {
        let colors = Colors::for_theme(theme, studio_style);
        let mut style = egui::Style {
            visuals: match theme {
                Theme::Light => Visuals::light(),
                Theme::Dark => Visuals::dark(),
            },
            ..Default::default()
        };
        style.spacing.item_spacing = egui::vec2(12.0, 10.0);
        style.spacing.button_padding = egui::vec2(10.0, 5.0);
        style
            .text_styles
            .insert(TextStyle::Heading, FontId::proportional(27.0));
        style
            .text_styles
            .insert(TextStyle::Body, FontId::proportional(15.0));
        style
            .text_styles
            .insert(TextStyle::Button, FontId::proportional(15.0));
        style.visuals.selection.bg_fill = colors.border;
        style.visuals.selection.stroke = Stroke::new(1.0_f32, colors.accent);
        if studio_style == StudioStyle::RedAlert3 {
            red_alert_visuals(&mut style.visuals, colors);
        } else {
            classic_style(&mut style, colors);
        }
        context.set_style_of(theme, style);
    }
}

fn classic_style(style: &mut egui::Style, colors: Colors) {
    style.spacing.item_spacing = vec2(5.0, 3.0);
    style.spacing.button_padding = vec2(6.0, 2.0);
    style.spacing.interact_size = vec2(34.0, 19.0);
    style.spacing.icon_width = 13.0;
    style.spacing.icon_width_inner = 8.0;
    style.spacing.icon_spacing = 3.0;
    style.spacing.menu_margin = 3.into();
    for text in [
        TextStyle::Body,
        TextStyle::Button,
        TextStyle::Heading,
        TextStyle::Monospace,
        TextStyle::Small,
    ] {
        style
            .text_styles
            .insert(text, FontId::new(13.0, classic_family()));
    }
    let visuals = &mut style.visuals;
    visuals.window_corner_radius = CornerRadius::ZERO;
    visuals.menu_corner_radius = CornerRadius::ZERO;
    visuals.extreme_bg_color = if visuals.dark_mode {
        Color32::from_gray(28)
    } else {
        colors.background
    };
    visuals.selection.bg_fill = colors.signal.gamma_multiply(0.35);
    visuals.selection.stroke.color = colors.signal;
    let (control, hover, pressed, foreground) = if visuals.dark_mode {
        (61, 71, 83, 228)
    } else {
        (251, 247, 232, 0)
    };
    for (widget, fill, border) in [
        (&mut visuals.widgets.noninteractive, 0, colors.border),
        (&mut visuals.widgets.inactive, control, colors.border),
        (&mut visuals.widgets.hovered, hover, colors.signal),
        (&mut visuals.widgets.active, pressed, colors.signal),
        (&mut visuals.widgets.open, pressed, colors.signal),
    ] {
        widget.corner_radius = CornerRadius::ZERO;
        widget.expansion = 0.0;
        widget.bg_fill = Color32::from_gray(fill);
        widget.weak_bg_fill = widget.bg_fill;
        widget.bg_stroke = Stroke::new(1.0_f32, border);
        widget.fg_stroke = Stroke::new(1.0_f32, Color32::from_gray(foreground));
    }
}

pub fn classic_field(ui: &mut Ui) {
    if ui.visuals().dark_mode {
        return;
    }
    let visuals = ui.visuals_mut();
    visuals.extreme_bg_color = Color32::WHITE;
    visuals.widgets.inactive.bg_fill = Color32::WHITE;
    visuals.widgets.inactive.weak_bg_fill = Color32::from_gray(251);
    visuals.widgets.inactive.bg_stroke.color = Color32::from_gray(189);
}

pub fn build_checkbox(
    ui: &mut Ui,
    colors: Colors,
    checked: &mut bool,
    label: &str,
) -> egui::Response {
    let response = if colors.red_alert() {
        ui.checkbox(checked, RichText::new(label).size(16.0))
    } else {
        ui.checkbox(checked, label)
    };
    if !colors.red_alert() && *checked && response.enabled() && ui.is_rect_visible(response.rect) {
        let (_, square) = ui.spacing().icon_rectangles(response.rect);
        let blue = if response.is_pointer_button_down_on() {
            Color32::from_rgb(0, 84, 153)
        } else if response.hovered() {
            Color32::from_rgb(0, 103, 186)
        } else {
            Color32::from_rgb(0, 120, 215)
        };
        ui.painter().rect_filled(square, 1, blue);
        let center = square.center();
        ui.painter().add(Shape::line(
            vec![
                center + vec2(-3.3, 0.0),
                center + vec2(-0.9, 2.4),
                center + vec2(3.5, -2.4),
            ],
            Stroke::new(1.3_f32, Color32::WHITE),
        ));
    }
    response
}

#[cfg(all(windows, target_env = "msvc"))]
pub struct WindowIcons([windows_sys::Win32::UI::WindowsAndMessaging::HICON; 2]);

#[cfg(all(windows, target_env = "msvc"))]
impl WindowIcons {
    pub fn install(frame: &eframe::Frame) -> Option<Self> {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GetSystemMetrics, ICON_BIG, ICON_SMALL, IMAGE_ICON, LoadImageW, SM_CXICON, SM_CXSMICON,
            SM_CYICON, SM_CYSMICON, SendMessageW, WM_SETICON,
        };

        let RawWindowHandle::Win32(handle) = frame.window_handle().ok()?.as_raw() else {
            return None;
        };
        let module = unsafe { GetModuleHandleW(std::ptr::null()) };
        if module.is_null() {
            return None;
        }
        let mut icons = Self([std::ptr::null_mut(); 2]);
        let sizes = [
            (ICON_SMALL, SM_CXSMICON, SM_CYSMICON),
            (ICON_BIG, SM_CXICON, SM_CYICON),
        ];
        for (index, (kind, width, height)) in sizes.into_iter().enumerate() {
            // Give Windows a larger embedded image to render in its native icon slot.
            unsafe {
                let icon = LoadImageW(
                    module,
                    std::ptr::without_provenance(1),
                    IMAGE_ICON,
                    GetSystemMetrics(width) * 3 / 2,
                    GetSystemMetrics(height) * 3 / 2,
                    0,
                );
                if !icon.is_null() {
                    SendMessageW(handle.hwnd.get() as _, WM_SETICON, kind as _, icon as _);
                    icons.0[index] = icon;
                }
            }
        }
        Some(icons)
    }
}

#[cfg(all(windows, target_env = "msvc"))]
impl Drop for WindowIcons {
    fn drop(&mut self) {
        for icon in self.0.into_iter().filter(|icon| !icon.is_null()) {
            unsafe { windows_sys::Win32::UI::WindowsAndMessaging::DestroyIcon(icon) };
        }
    }
}

#[cfg(windows)]
pub fn set_white_title_bar(frame: &eframe::Frame, white: bool) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::Graphics::Dwm::{
        DWMWA_CAPTION_COLOR, DWMWA_COLOR_DEFAULT, DWMWA_TEXT_COLOR, DwmSetWindowAttribute,
    };

    let Ok(handle) = frame.window_handle() else {
        return;
    };
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        return;
    };
    let (caption, text) = if white {
        (0x00ff_ffff_u32, 0_u32)
    } else {
        (DWMWA_COLOR_DEFAULT, DWMWA_COLOR_DEFAULT)
    };
    for (attribute, color) in [(DWMWA_CAPTION_COLOR, caption), (DWMWA_TEXT_COLOR, text)] {
        // The frame owns the HWND, and DWM reads the COLORREF during this call.
        unsafe {
            DwmSetWindowAttribute(
                handle.hwnd.get() as _,
                attribute as u32,
                std::ptr::from_ref(&color).cast(),
                std::mem::size_of_val(&color) as u32,
            );
        }
    }
}

pub fn classic_button(label: &str, size: [f32; 2]) -> egui::Button<'_> {
    egui::Button::new(label)
        .min_size(size.into())
        .corner_radius(3)
}

pub fn classic_drop_arrow(ui: &Ui, rect: Rect, visuals: &egui::style::WidgetVisuals, _: bool) {
    let center = rect.center();
    ui.painter().add(Shape::line(
        vec![
            center + vec2(-3.5, -1.5),
            center + vec2(0.0, 2.0),
            center + vec2(3.5, -1.5),
        ],
        visuals.fg_stroke,
    ));
}

fn classic_family() -> egui::FontFamily {
    egui::FontFamily::Name("studio classic".into())
}

pub fn install_fonts(context: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let mut display = fonts.families[&egui::FontFamily::Proportional].clone();
    if let Some(windows) = std::env::var_os("WINDIR")
        && let Ok(font) = std::fs::read(PathBuf::from(windows).join("Fonts/bahnschrift.ttf"))
    {
        fonts.font_data.insert(
            "Bahnschrift".into(),
            egui::FontData::from_owned(font).into(),
        );
        display.insert(0, "Bahnschrift".into());
    }
    fonts.families.insert(display_family(), display);
    let mut classic = fonts.families[&egui::FontFamily::Proportional].clone();
    if let Some(windows) = std::env::var_os("WINDIR")
        && let Ok(font) = std::fs::read(PathBuf::from(windows).join("Fonts/micross.ttf"))
    {
        fonts.font_data.insert(
            "Microsoft Sans Serif".into(),
            egui::FontData::from_owned(font).into(),
        );
        classic.insert(0, "Microsoft Sans Serif".into());
    }
    fonts.families.insert(classic_family(), classic);
    for (red_alert, fallback, regular, bold) in [
        (false, classic_family(), "arial.ttf", "arialbd.ttf"),
        (
            true,
            egui::FontFamily::Monospace,
            "consola.ttf",
            "consolab.ttf",
        ),
    ] {
        let fallback = fonts.families[&fallback].clone();
        let faces = std::env::var_os("WINDIR").and_then(|windows| {
            let directory = PathBuf::from(windows).join("Fonts");
            Some((
                std::fs::read(directory.join(regular)).ok()?,
                std::fs::read(directory.join(bold)).ok()?,
            ))
        });
        if let Some((regular, bold)) = faces {
            for (emphasis, data) in [(false, regular), (true, bold)] {
                let family = log_family(red_alert, emphasis);
                let name = family.to_string();
                fonts
                    .font_data
                    .insert(name.clone(), egui::FontData::from_owned(data).into());
                let mut stack = fallback.clone();
                stack.insert(0, name);
                fonts.families.insert(family, stack);
            }
        } else {
            for emphasis in [false, true] {
                fonts
                    .families
                    .insert(log_family(red_alert, emphasis), fallback.clone());
            }
        }
    }
    context.set_fonts(fonts);
}

pub fn log_family(red_alert: bool, bold: bool) -> egui::FontFamily {
    let name = match (red_alert, bold) {
        (false, false) => "studio classic log",
        (false, true) => "studio classic log bold",
        (true, false) => "studio RA3 log",
        (true, true) => "studio RA3 log bold",
    };
    egui::FontFamily::Name(name.into())
}

pub fn bold_text(text: &str) -> RichText {
    RichText::new(text).family(log_family(false, true)).strong()
}

fn display_family() -> egui::FontFamily {
    egui::FontFamily::Name("studio display".into())
}

fn red_alert_visuals(visuals: &mut Visuals, colors: Colors) {
    let rgb = Color32::from_rgb;
    let (text, control, hover, pressed, input, warning) = if visuals.dark_mode {
        (
            rgb(242, 239, 229),
            rgb(43, 52, 61),
            rgb(56, 68, 79),
            rgb(94, 37, 43),
            rgb(24, 30, 36),
            rgb(245, 196, 115),
        )
    } else {
        (
            rgb(28, 35, 44),
            rgb(225, 232, 236),
            rgb(208, 221, 231),
            rgb(247, 215, 208),
            rgb(251, 252, 252),
            rgb(124, 69, 8),
        )
    };
    visuals.weak_text_color = Some(colors.muted);
    visuals.hyperlink_color = colors.accent;
    visuals.error_fg_color = colors.accent;
    visuals.warn_fg_color = warning;
    visuals.window_fill = colors.surface;
    visuals.panel_fill = colors.surface;
    visuals.window_stroke = Stroke::new(1.0_f32, colors.border);
    visuals.window_corner_radius = CornerRadius::same(colors.panel_radius);
    visuals.menu_corner_radius = visuals.window_corner_radius;
    visuals.extreme_bg_color = input;
    visuals.selection.bg_fill = pressed;
    let widgets = &mut visuals.widgets;
    for (widget, fill, border) in [
        (&mut widgets.noninteractive, colors.surface, colors.border),
        (&mut widgets.inactive, control, colors.border),
        (&mut widgets.hovered, hover, colors.muted),
        (&mut widgets.active, pressed, colors.accent),
        (&mut widgets.open, pressed, colors.accent),
    ] {
        widget.corner_radius = visuals.window_corner_radius;
        widget.bg_fill = fill;
        widget.weak_bg_fill = fill;
        widget.bg_stroke = Stroke::new(1.0_f32, border);
        widget.fg_stroke.color = text;
    }
}

const BRASS: Color32 = Color32::from_rgb(236, 164, 87);
const HEADER_TEXT: Color32 = Color32::from_rgb(255, 239, 218);

fn gradient(corners: [Pos2; 4], upper: Color32, lower: Color32) -> Shape {
    let mut mesh = egui::Mesh::default();
    for (point, color) in corners.into_iter().zip([upper, upper, lower, lower]) {
        mesh.colored_vertex(point, color);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    Shape::mesh(mesh)
}

fn steel(rect: Rect, upper: Color32, lower: Color32) -> Shape {
    gradient(
        [
            rect.left_top(),
            rect.right_top(),
            rect.right_bottom(),
            rect.left_bottom(),
        ],
        upper,
        lower,
    )
}

pub fn navigation_title(text: &str, colors: Colors, dark_mode: bool) -> RichText {
    if colors.red_alert() {
        RichText::new(text.to_ascii_uppercase())
            .family(display_family())
            .size(24.0)
            .color(if dark_mode {
                HEADER_TEXT
            } else {
                Color32::from_rgb(125, 23, 16)
            })
    } else {
        RichText::new(text).size(24.0).strong()
    }
}

const RED_ALERT_BUTTON_FONT_SIZE: f32 = 17.0;

pub fn red_alert_button_height(ui: &Ui) -> f32 {
    let font = FontId::proportional(RED_ALERT_BUTTON_FONT_SIZE);
    let label_height = ui.fonts_mut(|fonts| fonts.row_height(&font));
    ui.spacing()
        .interact_size
        .y
        .max(label_height.max(18.0) + 2.0 * ui.spacing().button_padding.y)
}

pub fn log_tab(ui: &mut Ui, colors: Colors, label: &str, selected: bool) -> egui::Response {
    if colors.red_alert() {
        return ui.selectable_label(selected, label);
    }
    let fill = if selected && !ui.visuals().dark_mode {
        Color32::from_gray(252)
    } else if selected {
        colors.surface
    } else if !ui.visuals().dark_mode {
        Color32::from_gray(240)
    } else {
        ui.visuals().widgets.inactive.bg_fill
    };
    ui.add(
        egui::Button::new(label)
            .min_size(vec2(if label == "⚙" { 24.0 } else { 0.0 }, 21.0))
            .fill(fill)
            .stroke(Stroke::new(1.0_f32, colors.border))
            .corner_radius(CornerRadius {
                nw: 2,
                ne: 2,
                sw: 0,
                se: 0,
            }),
    )
}

pub fn group_box(ui: &mut Ui, colors: Colors, name: &str, content: impl FnOnce(&mut Ui)) {
    if colors.red_alert() {
        section_heading(ui, colors, name);
        ui.add_space(4.0);
        content(ui);
        return;
    }
    let border = ui.painter().add(Shape::Noop);
    let group = Frame::new()
        .inner_margin(egui::Margin {
            left: 9,
            right: 6,
            top: 0,
            bottom: 8,
        })
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            let title = ui.label(name).rect;
            ui.add_space(6.0);
            content(ui);
            title
        });
    let title = group.inner.expand(2.0);
    let rect = group.response.rect.with_min_y(title.center().y);
    let line = |a, b| Shape::line_segment([a, b], Stroke::new(1.0_f32, colors.border));
    ui.painter().set(
        border,
        Shape::Vec(vec![
            line(rect.left_top(), pos2(title.left(), rect.top())),
            line(pos2(title.right(), rect.top()), rect.right_top()),
            line(rect.right_top(), rect.right_bottom()),
            line(rect.right_bottom(), rect.left_bottom()),
            line(rect.left_bottom(), rect.left_top()),
        ]),
    );
}

pub fn header_stripe(ui: &Ui, colors: Colors) {
    if !colors.red_alert() {
        return;
    }
    let stripe = ui.max_rect();
    ui.painter().add(steel(stripe, BRASS, colors.signal));
    let right = stripe.right() - 22.0;
    for offset in [0.0, 15.0, 30.0, 45.0] {
        let x = right - offset;
        ui.painter().add(Shape::convex_polygon(
            vec![
                pos2(x - 8.0, stripe.top()),
                pos2(x, stripe.top()),
                pos2(x - 6.0, stripe.bottom()),
                pos2(x - 14.0, stripe.bottom()),
            ],
            Color32::from_rgb(35, 40, 48),
            Stroke::NONE,
        ));
    }
}

pub fn page_heading(ui: &mut Ui, colors: Colors, title: &str, bold: bool) {
    let text = if bold {
        bold_text(title)
    } else if colors.red_alert() {
        RichText::new(title).family(display_family())
    } else {
        RichText::new(title)
    };
    ui.heading(text);
    if colors.red_alert() {
        let (_, rule) = ui.allocate_space(vec2(ui.available_width(), 2.0));
        ui.painter().rect_filled(rule, 0, colors.border);
        let accent = Rect::from_min_size(rule.min, vec2(rule.width().min(92.0), rule.height()));
        ui.painter().add(steel(accent, BRASS, colors.signal));
    }
    ui.add_space(12.0);
}

pub fn paint_workspace_art(ui: &Ui, colors: Colors, rect: Rect, artwork: &egui::TextureHandle) {
    if !rect.is_positive() {
        return;
    }

    let image_size = artwork.size_vec2();
    let horizontal_scale = rect.width() / image_size.x;
    let vertical_scale = rect.height() / image_size.y;
    let fit = horizontal_scale.min(vertical_scale);
    let fill = horizontal_scale.max(vertical_scale);
    let scale = egui::lerp(fit..=fill, 0.3).max(horizontal_scale);
    let image_rect = Rect::from_center_size(rect.center(), image_size * scale);
    let uv = Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0));

    let mut painter = ui.painter().clone();
    painter.set_clip_rect(rect);
    painter.image(artwork.id(), image_rect, uv, Color32::WHITE);

    let [red, green, blue, _] = colors.background.to_array();
    let tint = |alpha| Color32::from_rgba_unmultiplied(red, green, blue, alpha);
    let (left_alpha, right_alpha) = match ui.ctx().theme() {
        Theme::Dark => (85, 15),
        Theme::Light => (105, 34),
    };
    painter.add(gradient(
        [
            rect.left_bottom(),
            rect.left_top(),
            rect.right_top(),
            rect.right_bottom(),
        ],
        tint(left_alpha),
        tint(right_alpha),
    ));

    let mut fade = rect;
    fade.min.y += rect.height() * 0.65;
    painter.add(steel(fade, Color32::TRANSPARENT, colors.background));
}

pub fn section_heading(ui: &mut Ui, colors: Colors, title: &str) {
    if !colors.red_alert() {
        ui.label(title);
        return;
    }
    let slot = ui.painter().add(Shape::Noop);
    let label = ui.horizontal(|ui| {
        ui.add_space(8.0);
        ui.label(
            RichText::new(title)
                .family(display_family())
                .color(HEADER_TEXT),
        );
    });
    let mut band = label.response.rect.expand2(vec2(0.0, 4.0));
    band.set_right(ui.max_rect().right());
    ui.painter().set(
        slot,
        steel(
            band,
            Color32::from_rgb(56, 62, 70),
            Color32::from_rgb(28, 33, 40),
        ),
    );
    ui.painter().rect_filled(
        Rect::from_min_size(band.min, vec2(3.0, band.height())),
        0,
        BRASS,
    );
}

pub fn panel<R>(
    ui: &mut Ui,
    colors: Colors,
    contents: impl FnOnce(&mut Ui) -> R,
) -> egui::InnerResponse<R> {
    let frame = Frame::new()
        .fill(colors.surface)
        .stroke(Stroke::new(1.0_f32, colors.border))
        .corner_radius(colors.panel_radius)
        .inner_margin(if colors.red_alert() { 16 } else { 5 });
    if !colors.red_alert() {
        return frame.show(ui, contents);
    }
    let slot = ui.painter().add(Shape::Noop);
    let response = frame.fill(Color32::TRANSPARENT).show(ui, contents);
    let rect = response.response.rect.shrink(1.0);
    let lower = if ui.visuals().dark_mode {
        Color32::from_rgb(23, 29, 36)
    } else {
        Color32::from_rgb(223, 231, 238)
    };
    let lower = lower.gamma_multiply(f32::from(colors.surface.a()) / 255.0);
    ui.painter().set(
        slot,
        Shape::Vec(vec![
            steel(rect, colors.surface, lower),
            Shape::line_segment(
                [rect.left_top(), rect.right_top()],
                Stroke::new(1.0_f32, colors.muted.gamma_multiply(0.38)),
            ),
        ]),
    );
    response
}

#[derive(Clone)]
pub struct Artwork {
    directory: Option<PathBuf>,
}

const EMBEDDED_ARTWORK: &[(&str, &[u8])] = include!(concat!(env!("OUT_DIR"), "/embedded_theme.rs"));
pub const STUDIO_EMBLEM: &str = "studio-emblem.png";

impl Artwork {
    pub fn beside_executable() -> Self {
        let directory = std::env::current_exe()
            .ok()
            .and_then(|path| path.parent().map(|directory| directory.join("theme")));
        Self { directory }
    }

    fn read(&self, name: impl AsRef<Path>) -> Option<image::RgbaImage> {
        let name = name.as_ref();
        if name != Path::new(STUDIO_EMBLEM)
            && let Some(directory) = &self.directory
            && let Ok(reader) = image::ImageReader::open(directory.join(name))
            && let Some(pixels) = Self::decode(reader)
        {
            return Some(pixels);
        }

        let (_, bytes) = EMBEDDED_ARTWORK
            .iter()
            .find(|(path, _)| Path::new(path) == name)?;
        Self::decode(image::ImageReader::with_format(
            std::io::Cursor::new(bytes),
            image::ImageFormat::Png,
        ))
    }

    fn decode(
        mut reader: image::ImageReader<impl std::io::BufRead + std::io::Seek>,
    ) -> Option<image::RgbaImage> {
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(2048);
        limits.max_image_height = Some(2048);
        limits.max_alloc = Some(32 * 1024 * 1024);
        reader.limits(limits);
        Some(reader.decode().ok()?.into_rgba8())
    }

    pub fn icon(&self) -> Option<egui::IconData> {
        const SIZE: u32 = 64;
        let emblem = crate::emblem::trim_transparent_padding(self.read(STUDIO_EMBLEM)?)
            .resize(SIZE, SIZE, image::imageops::FilterType::Lanczos3)
            .into_rgba8();
        // Windows scales the window icon to square taskbar and title-bar slots.
        let mut icon = image::RgbaImage::new(SIZE, SIZE);
        image::imageops::replace(
            &mut icon,
            &emblem,
            i64::from((SIZE - emblem.width()) / 2),
            i64::from((SIZE - emblem.height()) / 2),
        );
        Some(egui::IconData {
            width: SIZE,
            height: SIZE,
            rgba: icon.into_raw(),
        })
    }

    pub fn texture(
        &self,
        context: &egui::Context,
        name: impl AsRef<Path>,
    ) -> Option<egui::TextureHandle> {
        let name = name.as_ref();
        let mut pixels = self.read(name)?;
        let mut options = egui::TextureOptions::LINEAR;
        if name == Path::new(STUDIO_EMBLEM) {
            pixels = crate::emblem::trim_transparent_padding(pixels).into_rgba8();
            options = options.with_mipmap_mode(Some(egui::TextureFilter::Linear));
        }
        let size = [pixels.width() as usize, pixels.height() as usize];
        let image = egui::ColorImage::from_rgba_unmultiplied(size, pixels.as_raw());
        Some(context.load_texture(name.to_string_lossy(), image, options))
    }
}

fn red_alert_background(context: &egui::Context) -> Option<egui::TextureHandle> {
    Artwork::beside_executable().texture(context, "red-alert-3/wallpaper.png")
}

pub enum Wallpaper {
    Pending,
    Loading(Receiver<Option<egui::TextureHandle>>),
    Ready(Option<egui::TextureHandle>),
}

impl Wallpaper {
    pub fn update(&mut self, context: &egui::Context, enabled: bool) {
        match self {
            Self::Pending if enabled => {
                if context.cumulative_frame_nr() == 0 {
                    context.request_repaint();
                    return;
                }
                let (sender, receiver) = mpsc::channel();
                let context = context.clone();
                if thread::Builder::new()
                    .name("wallpaper loader".into())
                    .spawn(move || {
                        let wallpaper = red_alert_background(&context);
                        let _ = sender.send(wallpaper);
                        context.request_repaint();
                    })
                    .is_ok()
                {
                    *self = Self::Loading(receiver);
                }
            }
            Self::Loading(receiver) => match receiver.try_recv() {
                Ok(texture) => *self = Self::Ready(texture),
                Err(TryRecvError::Disconnected) => *self = Self::Ready(None),
                Err(TryRecvError::Empty) => {}
            },
            _ => {}
        }
    }

    pub fn texture(&self) -> Option<&egui::TextureHandle> {
        match self {
            Self::Ready(texture) => texture.as_ref(),
            _ => None,
        }
    }
}

#[derive(Clone)]
pub struct RedAlertControls {
    idle: egui::TextureHandle,
    hover: egui::TextureHandle,
    highlight: Option<egui::TextureHandle>,
    pressed: egui::TextureHandle,
    disabled: egui::TextureHandle,
    arrow: egui::TextureHandle,
    disabled_arrow: egui::TextureHandle,
}

impl RedAlertControls {
    pub fn load(artwork: &Artwork, context: &egui::Context) -> Option<Self> {
        let texture = |name| artwork.texture(context, format!("red-alert-3/{name}.png"));
        Some(Self {
            idle: texture("button-idle")?,
            hover: texture("button-hover")?,
            highlight: texture("button-highlight"),
            pressed: texture("button-pressed")?,
            disabled: texture("button-disabled")?,
            arrow: texture("dropdown-arrow")?,
            disabled_arrow: texture("dropdown-disabled")?,
        })
    }

    fn background(&self, ui: &egui::Ui, slot: egui::layers::ShapeIdx, response: &egui::Response) {
        if !ui.is_rect_visible(response.rect) {
            return;
        }
        let pressed = response.is_pointer_button_down_on();
        let hover_frame = self.highlight.as_ref().and_then(|_| {
            hover_frame(
                ui,
                response.id,
                response.enabled() && response.hovered() && !pressed,
            )
        });
        let texture = if !response.enabled() {
            &self.disabled
        } else if pressed {
            &self.pressed
        } else if response.hovered() || response.has_focus() {
            &self.hover
        } else {
            &self.idle
        };
        let rect = response.rect;
        // Keep the frame caps proportional when button labels change the width.
        let [width, height] = texture.size();
        let cap = 16.0 / 165.0;
        let edge = (rect.height() * width as f32 / height as f32 * cap).min(rect.width() / 2.0);
        let x = [
            rect.left(),
            rect.left() + edge,
            rect.right() - edge,
            rect.right(),
        ];
        let u = [0.0, cap, 1.0 - cap, 1.0];
        let mut mesh = egui::Mesh::with_texture(texture.id());
        for column in 0..3 {
            mesh.add_rect_with_uv(
                egui::Rect::from_min_max(
                    egui::pos2(x[column], rect.top()),
                    egui::pos2(x[column + 1], rect.bottom()),
                ),
                egui::Rect::from_min_max(
                    egui::pos2(u[column], 0.0),
                    egui::pos2(u[column + 1], 1.0),
                ),
                Color32::WHITE,
            );
        }
        let background = egui::Shape::mesh(mesh);
        let shape = match (&self.highlight, hover_frame) {
            (Some(highlight), Some(frame)) => {
                egui::Shape::Vec(vec![background, hover_highlight(rect, highlight, frame)])
            }
            _ => background,
        };
        ui.painter().set(slot, shape);
    }

    pub fn button(
        &self,
        ui: &mut egui::Ui,
        button: egui::Button<'_>,
        enabled: bool,
    ) -> egui::Response {
        let slot = ui.painter().add(egui::Shape::Noop);
        let layout = (*ui.layout())
            .with_main_align(egui::Align::Center)
            .with_cross_align(egui::Align::Center);
        let response = ui
            .scope_builder(egui::UiBuilder::new().layout(layout), |ui| {
                ui.visuals_mut().override_text_color = Some(Color32::WHITE);
                ui.style_mut().text_styles.insert(
                    TextStyle::Button,
                    FontId::proportional(RED_ALERT_BUTTON_FONT_SIZE),
                );
                ui.add_enabled(
                    enabled,
                    button.fill(Color32::TRANSPARENT).stroke(Stroke::NONE),
                )
            })
            .inner;
        self.background(ui, slot, &response);
        response
    }

    pub fn dropdown(
        &self,
        ui: &mut egui::Ui,
        dropdown: egui::ComboBox,
        contents: impl FnOnce(&mut egui::Ui),
    ) -> egui::Response {
        let slot = ui.painter().add(egui::Shape::Noop);
        let enabled = ui.is_enabled();
        let arrow = if enabled {
            &self.arrow
        } else {
            &self.disabled_arrow
        };
        let arrow = egui::load::SizedTexture::from_handle(arrow);
        let response = ui
            .scope(|ui| {
                let widgets = &mut ui.visuals_mut().widgets;
                for widget in [
                    &mut widgets.inactive,
                    &mut widgets.hovered,
                    &mut widgets.active,
                    &mut widgets.open,
                ] {
                    widget.weak_bg_fill = Color32::TRANSPARENT;
                    widget.bg_stroke = Stroke::NONE;
                    widget.fg_stroke.color = Color32::WHITE;
                    widget.expansion = 0.0;
                }
                ui.spacing_mut().icon_width = 20.0;
                dropdown
                    .icon(move |ui, rect, _, open| {
                        // The SWF mirrors its normal arrow in the selected states.
                        let (top, bottom) = if enabled && open {
                            (1.0, 0.0)
                        } else {
                            (0.0, 1.0)
                        };
                        ui.painter().image(
                            arrow.id,
                            rect,
                            egui::Rect::from_min_max(egui::pos2(0.0, top), egui::pos2(1.0, bottom)),
                            Color32::WHITE,
                        );
                    })
                    .popup_style(egui::style::StyleModifier::new(|style| {
                        let visuals = &mut style.visuals;
                        visuals.window_fill = Color32::BLACK;
                        visuals.override_text_color = Some(Color32::WHITE);
                        visuals.window_stroke = Stroke::new(2.0_f32, Color32::from_rgb(188, 13, 0));
                        visuals.menu_corner_radius = CornerRadius::ZERO;
                        visuals.selection.bg_fill = Color32::from_rgb(106, 20, 12);
                        visuals.selection.stroke.color = Color32::WHITE;
                        let highlight = Color32::from_rgb(69, 48, 1);
                        visuals.widgets.hovered.weak_bg_fill = highlight;
                        visuals.widgets.active.weak_bg_fill = highlight;
                    }))
                    .show_ui(ui, contents)
                    .response
            })
            .inner;
        let open = egui::ComboBox::is_open(ui.ctx(), response.id);
        if ui.is_rect_visible(response.rect) {
            // The dropdown has a dark selection field with a red outline and its own arrow.
            let (fill, border) = if !response.enabled() {
                (Color32::from_gray(21), Color32::from_gray(70))
            } else if open || response.is_pointer_button_down_on() {
                (Color32::from_rgb(39, 8, 5), Color32::from_rgb(219, 63, 24))
            } else if response.hovered() || response.has_focus() {
                (Color32::from_rgb(29, 6, 4), Color32::from_rgb(210, 51, 15))
            } else {
                (Color32::from_rgb(15, 5, 4), Color32::from_rgb(188, 13, 0))
            };
            ui.painter().set(
                slot,
                egui::epaint::RectShape::new(
                    response.rect,
                    CornerRadius::ZERO,
                    fill,
                    Stroke::new(1.0_f32, border),
                    egui::StrokeKind::Inside,
                ),
            );
        }
        response
    }
}

fn hover_frame(ui: &Ui, id: egui::Id, hovered: bool) -> Option<usize> {
    const FPS: f64 = 30.0;
    const LAST_FRAME: usize = 16;
    let id = id.with("button hover start");
    if !hovered {
        ui.data_mut(|data| data.remove::<f64>(id));
        return None;
    }

    let now = ui.input(|input| input.time);
    let start = ui.data_mut(|data| *data.get_temp_mut_or_insert_with(id, || now));
    let elapsed = (now - start).max(0.0);
    let frame = (elapsed * FPS) as usize;
    if frame >= LAST_FRAME {
        return None;
    }
    ui.ctx()
        .request_repaint_after(std::time::Duration::from_secs_f64(
            ((frame + 1) as f64 / FPS - elapsed).max(0.001),
        ));
    Some(frame)
}

fn hover_highlight(button: Rect, texture: &egui::TextureHandle, frame: usize) -> egui::Shape {
    // Positions and opacity from std_MouseButton's Roll Over State Symbol.
    const X: [f32; 17] = [
        -1.0, 5.95, 12.95, 19.9, 26.85, 33.8, 40.8, 47.75, 54.75, 61.7, 68.65, 75.65, 82.6, 89.6,
        96.55, 103.55, 110.5,
    ];
    let opacity = (frame.min(16 - frame).min(4) * 255 / 4) as u8;
    let to_button =
        |x, y| button.left_top() + vec2(x * button.width() / 165.0, y * button.height() / 55.0);
    let image = Rect::from_min_max(to_button(X[frame], -1.0), to_button(X[frame] + 55.0, 54.0));
    let mask = Rect::from_min_max(to_button(15.1, 9.1), to_button(147.1, 43.9));
    let visible = image.intersect(mask);
    if opacity == 0 || !visible.is_positive() {
        return egui::Shape::Noop;
    }
    let uv_at = |point| {
        let offset: egui::Vec2 = point - image.min;
        egui::pos2(offset.x / image.width(), offset.y / image.height())
    };
    let uv = Rect::from_min_max(uv_at(visible.min), uv_at(visible.max));
    let mut mesh = egui::Mesh::with_texture(texture.id());
    mesh.add_rect_with_uv(visible, uv, Color32::from_white_alpha(opacity));
    egui::Shape::mesh(mesh)
}
