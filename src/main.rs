#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod build;
mod build_log;
mod command_line;
#[path = "../emblem.rs"]
mod emblem;
mod log_panel;
mod map_folders;
mod paths;
#[cfg(windows)]
mod shell_dialog;
mod theme;
mod updates;

use eframe::egui::{self, Frame, Margin, RichText, Ui};
use log_panel::LogPanel;
use serde::{Deserialize, Serialize};
use std::io;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::{Arc, mpsc};
use std::thread::{self, JoinHandle};
use std::time::Duration;
use theme::{Artwork, Colors, StudioStyle, Wallpaper};

const FONT_SIZES: [(u32, &str); 5] = [
    (85, "Tiny"),
    (95, "Small"),
    (100, "Medium"),
    (115, "Large"),
    (130, "Extra Large"),
];

fn font_size(saved: u32) -> u32 {
    FONT_SIZES
        .into_iter()
        .map(|(size, _)| size)
        .min_by_key(|size| size.abs_diff(saved))
        .unwrap_or(100)
}

const TITLE: &str = "Rust Mod Studio";
const THEME_KEY: &str = "appearance";
const RA3_BUILD_BUTTON_SIZE: egui::Vec2 = egui::vec2(156.0, 38.0);

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum LogTab {
    #[default]
    Build,
    Errors,
    History,
    Documentation,
    Settings,
}

fn main() -> ExitCode {
    let args = std::env::args_os().skip(1).collect::<Vec<_>>();
    if !args.is_empty() {
        return command_line::run(&args);
    }
    if let Err(error) = launch() {
        eprintln!("{error}");
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

fn launch() -> eframe::Result {
    let artwork = Artwork::beside_executable();
    let mut viewport = egui::ViewportBuilder::default()
        .with_title(TITLE)
        .with_inner_size([1130.0, 740.0])
        .with_min_inner_size([760.0, 570.0]);
    if let Some(icon) = artwork.icon() {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    eframe::run_native(
        TITLE,
        options,
        Box::new(move |context| {
            let mut studio = Studio::new(context, &artwork);
            studio.update_check.start(&context.egui_ctx, true);
            Ok(Box::new(studio))
        }),
    )
}

#[derive(Serialize, Deserialize)]
#[serde(default)]
struct Preferences {
    options: build::Options,
    style: StudioStyle,
    font_scale: u32,
    mod_name: String,
    version: String,
    map_version: String,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            options: build::Options::default(),
            style: StudioStyle::default(),
            font_scale: 100,
            mod_name: String::new(),
            version: "1.00".into(),
            map_version: String::new(),
        }
    }
}

struct ActiveBuild {
    worker: JoinHandle<io::Result<()>>,
    events: mpsc::Receiver<build_log::Event>,
    cancel: Arc<build::Cancellation>,
    step: &'static str,
    step_number: u8,
}

impl ActiveBuild {
    fn drain(&mut self, log: &mut LogPanel, limit: usize) {
        for event in self.events.try_iter().take(limit) {
            match event {
                build_log::Event::Line(line) => log.push(line),
                build_log::Event::Step(number, status) => {
                    self.step_number = number;
                    self.step = status;
                }
            }
        }
    }

    fn status(&self) -> &'static str {
        if self.cancel.requested() {
            "Cancelling build…"
        } else {
            self.step
        }
    }
}

struct Studio {
    appearance: egui::Theme,
    update_check: updates::Check,
    #[cfg(windows)]
    white_title_bar: Option<bool>,
    #[cfg(all(windows, target_env = "msvc"))]
    window_icons: Option<theme::WindowIcons>,
    log_tab: LogTab,
    header: Option<egui::TextureHandle>,
    cancel_icon: Option<egui::TextureHandle>,
    red_alert_art: Option<theme::RedAlertControls>,
    wallpaper: Wallpaper,
    sdk: PathBuf,
    mods: Vec<String>,
    mod_picker_open: bool,
    scan_error: Option<String>,
    preferences: Preferences,
    active: Option<ActiveBuild>,
    map_folders: Option<map_folders::MapFolders>,
    map_folders_error: Option<String>,
    status: String,
    close_after_build: bool,
    live_log: LogPanel,
    saved_files: Vec<PathBuf>,
    selected_log: Option<PathBuf>,
    saved_log_error: Option<String>,
    #[cfg(windows)]
    export_log: Option<PathBuf>,
    saved_log: LogPanel,
}

impl Studio {
    fn new(context: &eframe::CreationContext<'_>, artwork: &Artwork) -> Self {
        let appearance = match context
            .storage
            .and_then(|storage| storage.get_string(THEME_KEY))
            .as_deref()
        {
            Some("dark") => egui::Theme::Dark,
            _ => egui::Theme::Light,
        };
        context.egui_ctx.set_theme(appearance);
        let mut preferences: Preferences = context
            .storage
            .and_then(|storage| eframe::get_value(storage, "build_preferences"))
            .unwrap_or_default();
        preferences.font_scale = font_size(preferences.font_scale);
        context
            .egui_ctx
            .set_zoom_factor(preferences.font_scale as f32 / 100.0);
        theme::install_fonts(&context.egui_ctx);
        theme::install(&context.egui_ctx, preferences.style);
        let mut studio = Self {
            appearance,
            update_check: updates::Check::default(),
            #[cfg(windows)]
            white_title_bar: None,
            #[cfg(all(windows, target_env = "msvc"))]
            window_icons: None,
            log_tab: LogTab::Build,
            header: artwork.texture(&context.egui_ctx, theme::STUDIO_EMBLEM),
            cancel_icon: artwork.texture(&context.egui_ctx, "cancel.png"),
            red_alert_art: theme::RedAlertControls::load(artwork, &context.egui_ctx),
            wallpaper: Wallpaper::Pending,
            sdk: paths::sdk_root().unwrap_or_default(),
            mods: Vec::new(),
            mod_picker_open: false,
            scan_error: None,
            preferences,
            active: None,
            map_folders: None,
            map_folders_error: None,
            status: String::new(),
            close_after_build: false,
            live_log: LogPanel::default(),
            saved_files: Vec::new(),
            selected_log: None,
            saved_log_error: None,
            #[cfg(windows)]
            export_log: None,
            saved_log: LogPanel::default(),
        };
        let options = &mut studio.preferences.options;
        options.set_cache_cleanup(options.all_cache_cleanup_enabled());
        studio.scan_mods();
        studio
    }

    fn scan_mods(&mut self) {
        self.scan_error = None;
        match build::discover_mods(&self.sdk) {
            Ok(mods) => {
                self.mods = mods;
                if !self.mods.contains(&self.preferences.mod_name) {
                    self.preferences.mod_name = self.mods.first().cloned().unwrap_or_default();
                }
            }
            Err(error) => {
                self.mods.clear();
                self.preferences.mod_name.clear();
                self.scan_error = Some(format!("Could not read the SDK Mods folder. {error}"));
            }
        }
    }

    fn start_build(&mut self) {
        if self.update_check.installing() {
            return;
        }
        let request = build::Request {
            sdk: self.sdk.clone(),
            mod_name: self.preferences.mod_name.clone(),
            version: self.preferences.version.trim().to_owned(),
            map_version: self.preferences.map_version.clone(),
            game_data: None,
            install: None,
            options: self.preferences.options.clone(),
        };
        let (sender, events) = mpsc::channel();
        let cancel = Arc::new(build::Cancellation::default());
        let worker_cancel = Arc::clone(&cancel);
        self.live_log.clear();
        self.log_tab = LogTab::Build;
        match thread::Builder::new()
            .name("mod build".into())
            .spawn(move || {
                build::run(request, &worker_cancel, &mut |event| {
                    let _ = sender.send(event);
                })
            }) {
            Ok(worker) => {
                self.active = Some(ActiveBuild {
                    worker,
                    events,
                    cancel,
                    step: "Starting build…",
                    step_number: 0,
                });
            }
            Err(error) => self.build_failure(format!("Could not start the build. {error}")),
        }
    }

    fn build_failure(&mut self, message: String) {
        if !self.live_log.has_critical_errors() {
            self.live_log.push(format!("Critical: {message}"));
        }
        self.status = message;
    }

    fn cancel_build(&mut self) {
        if let Some(active) = &self.active {
            active.cancel.request();
        }
    }

    fn poll_build(&mut self, context: &egui::Context, frame: &eframe::Frame) {
        if self.active.is_some() && context.input(|input| input.viewport().close_requested()) {
            context.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.close_after_build = true;
            self.cancel_build();
        }
        let Some(active) = &mut self.active else {
            return;
        };
        #[cfg(windows)]
        let previous_step = active.step_number;
        active.drain(&mut self.live_log, 8192);
        if active.worker.is_finished() {
            #[cfg(windows)]
            shell_dialog::taskbar_progress(frame, None);
            let mut active = self.active.take().unwrap();
            active.drain(&mut self.live_log, usize::MAX);
            match active.worker.join() {
                Ok(Ok(())) => self.status = "Build completed".into(),
                Ok(Err(error)) if error.kind() == io::ErrorKind::Interrupted => {
                    self.status = "Build cancelled".into();
                }
                Ok(Err(error)) => self.build_failure(error.to_string()),
                Err(_) => self.build_failure("The build worker stopped unexpectedly.".into()),
            }
            self.refresh_logs();
            if self.close_after_build {
                context.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        } else {
            #[cfg(windows)]
            if active.step_number != previous_step {
                shell_dialog::taskbar_progress(frame, Some(active.step_number));
            }
            context.request_repaint_after(Duration::from_millis(50));
        }
    }

    fn refresh_logs(&mut self) {
        self.saved_files = build_log::saved_logs(&self.sdk.join("buildlogs"));
        self.selected_log = None;
        self.saved_log_error = None;
        self.saved_log.clear();
        if let Some(path) = self.saved_files.first().cloned() {
            self.open_log(path);
        }
    }

    fn open_log(&mut self, path: PathBuf) {
        self.saved_log_error = None;
        match std::fs::read_to_string(&path) {
            Ok(text) => self.saved_log.load(&text),
            Err(error) => self
                .saved_log
                .load(&format!("Error: Could not read the log. {error}")),
        }
        self.selected_log = Some(path);
    }

    fn log_tabs(&mut self, ui: &mut Ui, colors: Colors) {
        let row_height = if colors.red_alert() {
            ui.text_style_height(&egui::TextStyle::Button) + 2.0 * ui.spacing().button_padding.y
        } else {
            21.0
        };
        ui.allocate_ui_with_layout(
            egui::vec2(ui.available_width(), row_height),
            egui::Layout::right_to_left(egui::Align::Center),
            |ui| {
                ui.spacing_mut().item_spacing.x = if colors.red_alert() { 6.0 } else { 0.0 };
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                let gear = theme::log_tab(ui, colors, "⚙", self.log_tab == LogTab::Settings)
                    .on_hover_text("Settings");
                gear.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::WidgetType::Button, gear.enabled(), "Settings")
                });
                if gear.clicked() {
                    self.map_folders_error = None;
                    self.log_tab = LogTab::Settings;
                }
                ui.allocate_ui_with_layout(
                    egui::vec2(ui.available_width(), row_height),
                    egui::Layout::left_to_right(egui::Align::Center).with_main_wrap(true),
                    |ui| {
                        for (tab, label) in [
                            (LogTab::Build, "Build Log"),
                            (LogTab::Errors, "Error Log"),
                            (LogTab::History, "Log History"),
                            (LogTab::Documentation, "Documentation"),
                        ] {
                            if theme::log_tab(ui, colors, label, self.log_tab == tab).clicked() {
                                if tab == LogTab::History && self.log_tab != LogTab::History {
                                    self.refresh_logs();
                                }
                                self.log_tab = tab;
                            }
                        }
                    },
                );
            },
        );
    }

    fn show_log_tab(&mut self, ui: &mut Ui, colors: Colors) {
        match self.log_tab {
            LogTab::Build => self
                .live_log
                .show_live_output(ui, colors, self.active.is_none()),
            LogTab::Errors => self.live_log.show_errors(ui, colors, true),
            LogTab::History => self.logs(ui, colors),
            LogTab::Documentation => documentation(ui, colors),
            LogTab::Settings => {
                egui::ScrollArea::vertical()
                    .id_salt("settings")
                    .auto_shrink([false, true])
                    .show(ui, |ui| self.settings(ui, colors));
            }
        }
    }

    fn classic_build(&mut self, ui: &mut Ui, colors: Colors) {
        egui::SidePanel::left("mod build splitter")
            .default_width(223.0)
            .width_range(223.0..=355.0)
            .show_separator_line(false)
            .frame(Frame::new().inner_margin(Margin {
                left: 3,
                right: 7,
                top: 3,
                bottom: 3,
            }))
            .show_inside(ui, |ui| {
                ui.set_width(ui.available_width());
                egui::TopBottomPanel::bottom("classic build status")
                    .show_separator_line(false)
                    .frame(Frame::new())
                    .show_inside(ui, |ui| self.build_status(ui, colors));
                egui::ScrollArea::vertical()
                    .id_salt("classic build options")
                    .show(ui, |ui| {
                        theme::group_box(ui, colors, "Mod Build", |ui| {
                            ui.add_enabled_ui(self.active.is_none(), |ui| {
                                self.build_options(ui, colors);
                                self.build_button(ui, colors);
                            });
                        });
                    });
            });

        egui::CentralPanel::default()
            .frame(Frame::new())
            .show_inside(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                self.log_tabs(ui, colors);
                if self.log_tab == LogTab::Documentation {
                    Frame::new()
                        .fill(if ui.visuals().dark_mode {
                            colors.background
                        } else {
                            egui::Color32::from_gray(252)
                        })
                        .stroke(egui::Stroke::new(1.0_f32, colors.border))
                        .inner_margin(6)
                        .show(ui, |ui| self.show_log_tab(ui, colors));
                    return;
                }
                let fill = if ui.visuals().dark_mode {
                    colors.surface
                } else {
                    egui::Color32::from_gray(252)
                };
                Frame::new()
                    .fill(fill)
                    .stroke(egui::Stroke::new(1.0_f32, colors.border))
                    .inner_margin(6)
                    .show(ui, |ui| {
                        ui.set_min_size(ui.available_size());
                        if self.log_tab == LogTab::Build {
                            ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
                                self.log_buttons(ui, colors, 28.0);
                                ui.add_space(4.0);
                                ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                                    self.show_log_tab(ui, colors);
                                });
                            });
                        } else {
                            self.show_log_tab(ui, colors);
                        }
                    });
            });
    }

    fn log_buttons(&mut self, ui: &mut Ui, colors: Colors, height: f32) {
        ui.allocate_ui_with_layout(
            egui::vec2(ui.available_width(), height),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.add_space(24.0);
                let can_cancel = self
                    .active
                    .as_ref()
                    .is_some_and(|build| !build.cancel.requested());
                let art = self.red_alert_art();
                let cancel = if colors.red_alert() {
                    action("Cancel", art.and(self.cancel_icon.as_ref()))
                        .min_size(log_button_size(height))
                } else {
                    theme::classic_button("Cancel", log_button_size(height).into())
                };
                if studio_button(ui, art, cancel, can_cancel).clicked() {
                    self.cancel_build();
                }
                ui.add_space(24.0);
                let clear = if colors.red_alert() {
                    egui::Button::new("Clear Build Log").min_size(log_button_size(height))
                } else {
                    theme::classic_button("Clear Build Log", log_button_size(height).into())
                };
                if studio_button(
                    ui,
                    self.red_alert_art(),
                    clear,
                    self.active.is_none() && !self.live_log.is_empty(),
                )
                .clicked()
                {
                    self.live_log.clear();
                }
            },
        );
    }

    fn build(&mut self, ui: &mut Ui, colors: Colors) {
        let idle = self.active.is_none();
        let padding = 16.0;
        let gap = ui.spacing().item_spacing.x;
        let options_width = 268.0;
        let log_width = (ui.available_width() - options_width - gap).max(0.0);
        let status_gap = 2.0;
        let status_height = ui.text_style_height(&egui::TextStyle::Body);
        let button_height = theme::red_alert_button_height(ui);
        let height = (ui.available_height()
            - 2.0 * (padding + 1.0)
            - status_gap
            - status_height
            - ui.spacing().item_spacing.y)
            .max(170.0);
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                theme::panel(ui, colors, |ui| {
                    ui.set_width(options_width - 2.0 * (padding + 1.0));
                    ui.set_height(height);
                    theme::section_heading(ui, colors, "Mod Build");
                    ui.spacing_mut().scroll.floating_allocated_width = 0.0;
                    let footer_height = button_height.max(RA3_BUILD_BUTTON_SIZE.y)
                        + 2.0 * ui.spacing().item_spacing.y;
                    egui::ScrollArea::vertical()
                        .id_salt("build options")
                        .auto_shrink([false, true])
                        .max_height((ui.available_height() - footer_height).max(0.0))
                        .show(ui, |ui| {
                            ui.add_enabled_ui(idle, |ui| {
                                self.build_options(ui, colors);
                            });
                        });
                    self.build_button(ui, colors);
                });
            });
            ui.vertical(|ui| {
                theme::panel(ui, colors, |ui| {
                    ui.set_width(log_width - 2.0 * (padding + 1.0));
                    ui.set_height(height);
                    self.log_tabs(ui, colors);
                    ui.separator();
                    if self.log_tab == LogTab::Build {
                        ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
                            self.log_buttons(ui, colors, button_height);
                            ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                                self.show_log_tab(ui, colors);
                            });
                        });
                    } else {
                        self.show_log_tab(ui, colors);
                    }
                });
            });
        });

        ui.add_space(status_gap);
        self.build_status(ui, colors);
    }

    fn build_status(&self, ui: &mut Ui, colors: Colors) {
        let status = if let Some(error) = &self.scan_error {
            error.as_str()
        } else if self.mods.is_empty() {
            "No buildable mods found in this SDK."
        } else if let Some(active) = &self.active {
            active.status()
        } else {
            self.status.as_str()
        };
        ui.add(egui::Label::new(RichText::new(status).color(colors.muted)).truncate());
    }

    fn red_alert_art(&self) -> Option<&theme::RedAlertControls> {
        match self.preferences.style {
            StudioStyle::Default => None,
            StudioStyle::RedAlert3 => self.red_alert_art.as_ref(),
        }
    }

    fn build_options(&mut self, ui: &mut Ui, colors: Colors) {
        let art = self.red_alert_art.clone().filter(|_| colors.red_alert());
        let viewport = ui.ctx().content_rect();
        let anchor = ui.next_widget_position().y;
        let row_height = ui.spacing().interact_size.y.max(
            ui.text_style_height(&egui::TextStyle::Button) + 2.0 * ui.spacing().button_padding.y,
        ) + ui.spacing().item_spacing.y;
        let menu_limit =
            (viewport.bottom() - anchor - row_height).max(anchor - viewport.top()) - 16.0;
        let dropdown = egui::ComboBox::from_id_salt("mod selection")
            .width(if colors.red_alert() {
                ui.available_width()
            } else {
                138.0
            })
            .height(menu_limit.max(row_height))
            .selected_text(if self.preferences.mod_name.is_empty() {
                "Select a mod".to_owned()
            } else {
                self.preferences.mod_name.clone()
            })
            .truncate();
        let was_open = std::mem::take(&mut self.mod_picker_open);
        let choose_mod = |ui: &mut Ui| {
            if !was_open {
                self.scan_mods();
            }
            self.mod_picker_open = true;
            let name = &mut self.preferences.mod_name;
            for candidate in &self.mods {
                let button = egui::Button::selectable(candidate == name, candidate);
                let button = if colors.red_alert() {
                    button.truncate()
                } else {
                    button
                };
                if ui.add(button).clicked() {
                    name.clone_from(candidate);
                }
            }
        };
        if let Some(art) = &art {
            art.dropdown(ui, dropdown, choose_mod);
        } else {
            ui.scope(|ui| {
                theme::classic_field(ui);
                ui.spacing_mut().button_padding.y = 4.0;
                dropdown
                    .icon(theme::classic_drop_arrow)
                    .show_ui(ui, choose_mod);
            });
        }
        let spacing = if colors.red_alert() { 7.0 } else { 6.0 };
        ui.add_space(spacing);
        theme::group_box(ui, colors, "Mod Build Options", |ui| {
            let options = &mut self.preferences.options;
            let extra_option_spacing = 2.0;
            let group_spacing = spacing - extra_option_spacing;
            ui.spacing_mut().item_spacing.y =
                if colors.red_alert() { 2.0 } else { 4.0 } + extra_option_spacing;
            if !colors.red_alert() {
                ui.spacing_mut().interact_size.y = 15.0;
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                theme::classic_field(ui);
            }
            let mut clear_cache = options.all_cache_cleanup_enabled();
            if theme::build_checkbox(ui, colors, &mut clear_cache, "Clear Build & Session Caches")
                .changed()
            {
                options.set_cache_cleanup(clear_cache);
            }
            theme::build_checkbox(ui, colors, &mut options.clear_mod, "Clear Built Mod");
            ui.add_space(group_spacing);
            theme::build_checkbox(ui, colors, &mut options.aptui, "Build AptUI");
            theme::build_checkbox(ui, colors, &mut options.global, "Build Global Data");
            theme::build_checkbox(ui, colors, &mut options.static_data, "Build Static Data");
            ui.add_space(group_spacing);
            theme::build_checkbox(ui, colors, &mut options.merge_assets, "Merge Assets");
            theme::build_checkbox(ui, colors, &mut options.fix_assets, "Fix Assets");
            ui.add_space(group_spacing);
            theme::build_checkbox(ui, colors, &mut options.maps, "Build Maps");
            ui.add_space(group_spacing);
            theme::build_checkbox(
                ui,
                colors,
                &mut options.include_big_files,
                "Include BIG Files",
            );
            theme::build_checkbox(ui, colors, &mut options.big, "Create BIG Files");
            theme::build_checkbox(ui, colors, &mut options.skudef, "Create Skudef Files");
            ui.add_space(group_spacing);
            theme::build_checkbox(ui, colors, &mut options.detailed, "Show Detailed Buildlog");
            ui.add_enabled_ui(options.skudef, |ui| {
                theme::build_checkbox(
                    ui,
                    colors,
                    &mut options.launch_after_build,
                    "Launch Game After Build",
                );
            });
            ui.add_space(group_spacing);
            ui.horizontal_top(|ui| {
                let width = if colors.red_alert() { 67.0 } else { 62.0 };
                ui.vertical(|ui| {
                    ui.label(if colors.red_alert() {
                        "Mod Version"
                    } else {
                        "Mod Version:"
                    });
                    ui.add(
                        egui::TextEdit::singleline(&mut self.preferences.version)
                            .desired_width(width),
                    );
                });
                ui.add_space(14.0);
                ui.vertical(|ui| {
                    ui.label(if colors.red_alert() {
                        "Map Version"
                    } else {
                        "Map Version:"
                    });
                    if ui
                        .add_enabled(
                            options.maps,
                            egui::TextEdit::singleline(&mut self.preferences.map_version)
                                .desired_width(width),
                        )
                        .changed()
                    {
                        self.preferences.map_version.retain(|character| {
                            character.is_ascii_alphanumeric() || matches!(character, '.' | '_')
                        });
                        self.preferences.map_version.truncate(64);
                    }
                });
            });
        });
    }

    fn build_button(&mut self, ui: &mut Ui, colors: Colors) {
        ui.add_space(if colors.red_alert() { 7.0 } else { 6.0 });
        let can_build = self.active.is_none()
            && !self.update_check.installing()
            && !self.preferences.mod_name.is_empty();
        let button = if colors.red_alert() {
            let art = self.red_alert_art();
            ui.allocate_ui_with_layout(
                RA3_BUILD_BUTTON_SIZE,
                egui::Layout::top_down(egui::Align::Center),
                |ui| {
                    studio_button(
                        ui,
                        art,
                        egui::Button::new("Build").min_size(RA3_BUILD_BUTTON_SIZE),
                        can_build,
                    )
                },
            )
            .inner
        } else {
            let size = egui::vec2(ui.available_width(), 30.0);
            ui.allocate_ui_with_layout(size, egui::Layout::top_down(egui::Align::Center), |ui| {
                let button = theme::classic_button("Build Mod", [size.x, size.y]);
                ui.add_enabled(
                    can_build,
                    button.stroke(egui::Stroke::new(1.0_f32, colors.signal)),
                )
            })
            .inner
        };
        if button.clicked() {
            self.start_build();
            ui.ctx().request_repaint();
        }
    }

    fn logs(&mut self, ui: &mut Ui, colors: Colors) {
        ui.scope(|ui| {
            if self.saved_files.is_empty() {
                ui.label(RichText::new("No saved Build Logs").color(colors.muted));
            } else {
                let mut selected = None;
                ui.horizontal_wrapped(|ui| {
                    for file in &self.saved_files {
                        let label = file.file_name().unwrap_or_default().to_string_lossy();
                        if ui
                            .selectable_label(self.selected_log.as_ref() == Some(file), label)
                            .clicked()
                        {
                            selected = Some(file.clone());
                        }
                    }
                });
                if let Some(file) = selected {
                    self.open_log(file);
                }
                ui.add_space(8.0);
            }
            ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
                let height = if colors.red_alert() {
                    theme::red_alert_button_height(ui)
                } else {
                    28.0
                };
                ui.allocate_ui_with_layout(
                    egui::vec2(ui.available_width(), height),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        ui.add_space(24.0);
                        for (label, enabled) in [
                            (
                                "Save Build Log",
                                cfg!(windows) && self.selected_log.is_some(),
                            ),
                            (
                                "Delete Saved Log",
                                self.active.is_none() && self.selected_log.is_some(),
                            ),
                        ] {
                            let button = if colors.red_alert() {
                                egui::Button::new(label).min_size(log_button_size(height))
                            } else {
                                theme::classic_button(label, log_button_size(height).into())
                            };
                            if studio_button(ui, self.red_alert_art(), button, enabled).clicked()
                                && let Some(path) = self.selected_log.as_deref()
                            {
                                if label == "Save Build Log" {
                                    #[cfg(windows)]
                                    {
                                        self.export_log = Some(path.to_owned());
                                    }
                                } else {
                                    match build_log::delete_saved_log(
                                        &self.sdk.join("buildlogs"),
                                        path,
                                    ) {
                                        Ok(()) => self.refresh_logs(),
                                        Err(error) => {
                                            self.saved_log_error = Some(format!(
                                                "Could not delete the saved log. {error}"
                                            ));
                                        }
                                    }
                                }
                            }
                            ui.add_space(24.0);
                        }
                    },
                );
                ui.add_space(4.0);
                if let Some(error) = &self.saved_log_error {
                    ui.colored_label(ui.visuals().error_fg_color, error);
                }
                ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                    self.saved_log.show_output(ui, colors, false);
                });
            });
        });
    }

    fn settings(&mut self, ui: &mut Ui, colors: Colors) {
        if colors.red_alert() {
            ui.spacing_mut().item_spacing.y = 5.0;
        }
        theme::page_heading(ui, colors, "Settings", false);
        theme::panel(ui, colors, |ui| {
            ui.set_min_width(ui.available_width());
            theme::section_heading(ui, colors, "Appearance");
            let previous_appearance = self.appearance;
            let previous_style = self.preferences.style;
            let previous_font_scale = self.preferences.font_scale;
            ui.add_space(6.0);
            let mut font = egui::TextStyle::Body.resolve(ui.style());
            font.family = theme::log_family(false, true);
            let labels = ["Color Mode", "Style", "Font Size"].map(|text| {
                ui.painter().layout_no_wrap(
                    text.to_owned(),
                    font.clone(),
                    ui.visuals().text_color(),
                )
            });
            let label_width = labels
                .iter()
                .map(|label| label.size().x)
                .fold(0.0, f32::max)
                + 20.0;
            ui.scope(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(8.0, 10.0);
                appearance_row(ui, &labels[0], label_width, |ui| {
                    let light =
                        ui.selectable_value(&mut self.appearance, egui::Theme::Light, "Light");
                    let dark = ui.selectable_value(&mut self.appearance, egui::Theme::Dark, "Dark");
                    light.union(dark)
                });
                appearance_row(ui, &labels[1], label_width, |ui| {
                    let [(first_style, first_label), (second_style, second_label)] =
                        StudioStyle::OPTIONS;
                    let first =
                        ui.selectable_value(&mut self.preferences.style, first_style, first_label);
                    let second = ui.selectable_value(
                        &mut self.preferences.style,
                        second_style,
                        second_label,
                    );
                    first.union(second)
                });
                appearance_row(ui, &labels[2], label_width, |ui| {
                    let dropdown = egui::ComboBox::from_id_salt("font size")
                        .width(112.0)
                        .selected_text(
                            FONT_SIZES
                                .iter()
                                .find(|&&(size, _)| size == previous_font_scale)
                                .map_or("Medium", |&(_, label)| label),
                        );
                    let choices = |ui: &mut Ui| {
                        for (size, label) in FONT_SIZES {
                            ui.selectable_value(&mut self.preferences.font_scale, size, label);
                        }
                    };
                    if let Some(art) = self.red_alert_art.as_ref().filter(|_| colors.red_alert()) {
                        art.dropdown(ui, dropdown, choices)
                    } else {
                        dropdown.show_ui(ui, choices).response
                    }
                });
            });
            if self.appearance != previous_appearance {
                ui.ctx().set_theme(self.appearance);
            }
            if self.preferences.style != previous_style {
                theme::install(ui.ctx(), self.preferences.style);
                ui.ctx().request_repaint();
            }
            if self.preferences.font_scale != previous_font_scale {
                ui.ctx()
                    .set_zoom_factor(self.preferences.font_scale as f32 / 100.0);
            }
        });
        ui.add_space(12.0);
        theme::panel(ui, colors, |ui| {
            ui.set_min_width(ui.available_width());
            ui.add_enabled_ui(self.active.is_none(), |ui| {
                ui.horizontal(|ui| {
                    let mod_name = &self.preferences.mod_name;
                    if studio_button(
                        ui,
                        self.red_alert_art(),
                        egui::Button::new("Map Folders…"),
                        !mod_name.is_empty(),
                    )
                    .clicked()
                    {
                        self.map_folders_error = None;
                        match map_folders::MapFolders::open(self.sdk.join("Mods").join(mod_name)) {
                            Ok(folders) => self.map_folders = Some(folders),
                            Err(error) => {
                                self.map_folders_error =
                                    Some(format!("Could not read mapdir.toml. {error}"));
                            }
                        }
                    }
                    if !mod_name.is_empty() {
                        ui.add(
                            egui::Label::new(RichText::new(mod_name).color(colors.muted))
                                .truncate(),
                        );
                    }
                });
                if let Some(error) = &self.map_folders_error {
                    ui.colored_label(ui.visuals().error_fg_color, error);
                }
            });
        });
        ui.add_space(12.0);
        theme::panel(ui, colors, |ui| {
            ui.set_min_width(ui.available_width());
            theme::section_heading(ui, colors, "Game Launch");
            if colors.red_alert() {
                ui.add_space(5.0);
            }
            theme::build_checkbox(
                ui,
                colors,
                &mut self.preferences.options.launch_windowed,
                "Windowed Mode",
            );
        });
        ui.add_space(12.0);
        theme::panel(ui, colors, |ui| {
            ui.set_min_width(ui.available_width());
            self.update_check.show(ui, self.active.is_none());
        });
    }
}

impl eframe::App for Studio {
    fn update(&mut self, context: &egui::Context, frame: &mut eframe::Frame) {
        #[cfg(all(windows, target_env = "msvc"))]
        if self.window_icons.is_none() {
            self.window_icons = theme::WindowIcons::install(frame);
        }
        if self.update_check.close_when_ready() {
            context.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        self.poll_build(context, frame);
        let style = self.preferences.style;
        self.wallpaper
            .update(context, style == StudioStyle::RedAlert3);
        let appearance = context.theme();
        let colors = Colors::for_theme(appearance, style);
        #[cfg(windows)]
        {
            let white = !colors.red_alert() && appearance == egui::Theme::Light;
            if self.white_title_bar != Some(white) {
                theme::set_white_title_bar(frame, white);
                self.white_title_bar = Some(white);
            }
        }
        if colors.red_alert() {
            egui::TopBottomPanel::top("branding")
                .frame(
                    Frame::new()
                        .fill(colors.surface)
                        .inner_margin(Margin::symmetric(18, 8)),
                )
                .show(context, |ui| {
                    ui.horizontal(|ui| {
                        if let Some(header) = &self.header {
                            ui.add(
                                egui::Image::from_texture(header).max_size(egui::vec2(96.0, 58.0)),
                            );
                        }
                        ui.label(theme::navigation_title(
                            TITLE,
                            colors,
                            ui.visuals().dark_mode,
                        ));
                    });
                });
            egui::TopBottomPanel::top("accent")
                .exact_height(4.0)
                .frame(Frame::new().fill(colors.signal))
                .show(context, |ui| theme::header_stripe(ui, colors));
        }
        let workspace_margin = if colors.red_alert() {
            Margin::symmetric(18, 12)
        } else {
            Margin::ZERO
        };
        egui::CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(colors.background)
                    .inner_margin(workspace_margin),
            )
            .show(context, |ui| {
                let mut colors = colors;
                if colors.red_alert()
                    && let Some(artwork) = self.wallpaper.texture()
                {
                    let workspace = ui.max_rect() + workspace_margin;
                    theme::paint_workspace_art(ui, colors, workspace, artwork);
                    if self.active.is_none() {
                        colors.surface = colors.surface.gamma_multiply(0.75);
                    }
                }
                if colors.red_alert() {
                    self.build(ui, colors);
                } else {
                    self.classic_build(ui, colors);
                }
            });
        #[cfg(windows)]
        if let Some(source) = self.export_log.take() {
            self.saved_log_error = (|| -> io::Result<()> {
                if let Some(target) = shell_dialog::save_build_log(frame, &source)? {
                    let contents = std::fs::read(source)?;
                    std::fs::write(target, contents)?;
                }
                Ok(())
            })()
            .err()
            .map(|error| format!("Could not save the build log. {error}"));
        }
        if let Some(folders) = &mut self.map_folders
            && folders.show(context, frame)
        {
            self.map_folders = None;
        }
        self.update_check.notice(context, self.active.is_none());
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        let value = match self.appearance {
            egui::Theme::Dark => "dark",
            egui::Theme::Light => "light",
        };
        storage.set_string(THEME_KEY, value.to_owned());
        eframe::set_value(storage, "build_preferences", &self.preferences);
    }
}

fn credits_content(ui: &mut Ui) {
    ui.set_min_width(ui.available_width());
    ui.vertical_centered(|ui| {
        ui.label("Rust Binary Asset Builder and Rust Mod Studio");
    });
    ui.separator();
    for (index, (role, text)) in [
        ("Engineer", "Rxzz0"),
        ("Designer", "Rxzz0, Gamezerve, Mavtor"),
        (
            "Tester",
            "Rxzz0, Gamezerve, Mavtor, Chrishabis, Master Purple",
        ),
        ("Thanks to", "Bibber: Original SDK Expansion"),
    ]
    .into_iter()
    .enumerate()
    {
        if index > 0 {
            ui.add_space(10.0);
        }
        ui.vertical_centered(|ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            ui.label(theme::bold_text(role));
            ui.label(text);
        });
    }
}

fn documentation(ui: &mut Ui, colors: Colors) {
    let panel_colors = Colors::for_theme(
        ui.ctx().theme(),
        if colors.red_alert() {
            StudioStyle::RedAlert3
        } else {
            StudioStyle::Default
        },
    );
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        theme::page_heading(ui, colors, "Documentation", true);
        theme::panel(ui, panel_colors, |ui| {
            ui.set_min_width(ui.available_width());
            for (title, text) in [
                ("Compiling Mods", "Select a mod, choose the build options below, and click Build Mod."),
                ("Clear Build & Session Caches", "The build cache stores compiled art and audio. If you remove an asset and later add it back unchanged, the compiler can reuse it. The session cache tracks the previous build, reuses unchanged assets, updates changed assets, and drops removed assets. This option clears both caches."),
                ("Clear Built Mod", r"Deletes the selected mod’s generated files under BuiltMods\Mods\[ModName]. Create BIG Files packs the generated files, excluding loose .asset files."),
                ("Build AptUI", r"Compiles the user interface streams from Mods\[ModName]\Data\AptUI\*.xml."),
                ("Build Global Data", r"Compiles assets that must load first, such as MPGameRules. Include them from Mods\[ModName]\Data\AdditionalMaps\MapMetaData_*.xml, such as MapMetaData_Mod.xml. The naming lets the game load this data globally."),
                ("Build Static Data", r"Compiles models, textures, GameObjects, and other static assets included by Mods\[ModName]\Data\Mod.xml. Keep global assets in their global XML stream."),
                ("Merge Assets", r"Adds extracted .asset and .cdata files from Mods\[ModName]\Assets\[StreamName]. For example, Assets\Mod goes into the static stream."),
                ("Fix Assets", "Resolves linked references, including WorldBuilder models such as civilian structures, and prepares level-of-detail streams."),
                ("Build Maps", r"Rebuilds maps with source XML and replaces the generated map stream after a successful compile. Merge Assets includes loose archives from each map’s Assets folder. Fix Assets applies WorldBuilder links and hashes. Use Map Folders in Settings to add custom folders. Create BIG Files puts the maps under data\maps\official in Misc.big."),
                ("Include BIG Files", r"Create Mods\[ModName]\Bigs and put your existing .big archives directly inside. Studio copies them into the finished mod folder under their original names. Enable Create Skudef Files to load them in game."),
                ("Create BIG Files", r"Creates [ModName]_[ModVersion]_Streams.big for compiled streams and [ModName]_[ModVersion]_Misc.big for Misc files and maps in Documents\Red Alert 3\Mods\[ModName]. Tools\make-big.exe packs both archives."),
                ("Create Skudef Files", "Writes the list of BIG archives the game loads. The Skudef lets the Game Browser recognize the mod."),
                ("Show Detailed Buildlog", "Shows individual asset and stream diagnostics in the live and saved build logs."),
                ("Launch Game After Build", "Starts Red Alert 3 with the mod after a successful build. Requires Create Skudef Files. Enable Windowed Mode in Settings to start with -win."),
                ("Mod Version", "Sets the version used in BIG and Skudef filenames so the game can identify the build."),
                ("Map Version", "Leave this blank to write map.bin, map.imp, map.relo, and map.manifest. Enter a suffix such as .12 or _mod to version those files and write map.version."),
            ] {
                ui.label(theme::bold_text(title));
                ui.add(egui::Label::new(text).wrap());
                ui.add_space(8.0);
            }
        });
        ui.add_space(18.0);
        ui.vertical_centered(|ui| {
            ui.set_min_width(ui.available_width());
            theme::page_heading(ui, colors, "Credits", true);
        });
        theme::panel(ui, panel_colors, |ui| {
            ui.set_min_width(ui.available_width());
            credits_content(ui);
        });
    });
}

fn appearance_row(
    ui: &mut Ui,
    text: &Arc<egui::Galley>,
    label_width: f32,
    controls: impl FnOnce(&mut Ui) -> egui::Response,
) {
    ui.horizontal(|ui| {
        let (_, label) =
            ui.allocate_exact_size(egui::vec2(label_width, text.size().y), egui::Sense::hover());
        label.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, text.text()));
        let controls = controls(ui).labelled_by(label.id);
        let position = egui::pos2(
            label.rect.left(),
            controls.rect.center().y - text.size().y / 2.0,
        );
        ui.painter()
            .galley(position, text.clone(), ui.visuals().text_color());
    });
}

fn log_button_size(height: f32) -> egui::Vec2 {
    egui::vec2(114.0, height)
}

fn action<'a>(
    label: impl Into<egui::WidgetText> + 'a,
    icon: Option<&egui::TextureHandle>,
) -> egui::Button<'a> {
    if let Some(icon) = icon {
        let image = egui::Image::from_texture(icon).fit_to_exact_size(egui::vec2(18.0, 18.0));
        egui::Button::image_and_text(image, label)
    } else {
        egui::Button::new(label)
    }
}

fn studio_button(
    ui: &mut Ui,
    art: Option<&theme::RedAlertControls>,
    button: egui::Button<'_>,
    enabled: bool,
) -> egui::Response {
    if let Some(art) = art {
        art.button(ui, button, enabled)
    } else {
        ui.add_enabled(enabled, button)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::App;

    #[test]
    fn opening_the_mod_picker_discovers_new_mods() {
        let context = egui::Context::default();
        let artwork = Artwork::beside_executable();
        let mut studio = Studio::new(
            &eframe::CreationContext::_new_kittest(context.clone()),
            &artwork,
        );
        studio.preferences.style = StudioStyle::Default;
        theme::install(&context, StudioStyle::Default);
        studio.sdk =
            std::env::temp_dir().join(format!("rust-mod-studio-picker-{}", std::process::id()));
        let initial = studio.sdk.join("Mods/Initial Mod/Data");
        let added = studio.sdk.join("Mods/New Mod/Data");
        std::fs::create_dir_all(&initial).unwrap();
        std::fs::write(initial.join("Mod.xml"), "<AssetDeclaration/>").unwrap();
        studio.scan_mods();
        std::fs::create_dir_all(&added).unwrap();
        std::fs::write(added.join("Mod.xml"), "<AssetDeclaration/>").unwrap();

        let mut frame = eframe::Frame::_new_kittest();
        let mut render = |events| {
            context.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1000.0, 700.0),
                    )),
                    events,
                    ..Default::default()
                },
                |context| studio.update(context, &mut frame),
            )
        };
        let output = render(Vec::new());
        let picker = output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text() == "Initial Mod" => {
                    Some(text.pos + text.galley.rect.center().to_vec2())
                }
                _ => None,
            })
            .expect("mod picker");
        let click = |pressed| egui::Event::PointerButton {
            pos: picker,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        render(vec![egui::Event::PointerMoved(picker), click(true)]);
        render(vec![click(false)]);
        assert_eq!(studio.mods, ["Initial Mod", "New Mod"]);
        assert_eq!(studio.preferences.mod_name, "Initial Mod");
        for directory in [initial, added] {
            std::fs::remove_file(directory.join("Mod.xml")).unwrap();
            std::fs::remove_dir(&directory).unwrap();
            std::fs::remove_dir(directory.parent().unwrap()).unwrap();
        }
        std::fs::remove_dir(studio.sdk.join("Mods")).unwrap();
        std::fs::remove_dir(&studio.sdk).unwrap();
    }

    #[test]
    fn compact_ra3_window_keeps_controls_visible_and_the_idle_log_clear() {
        let context = egui::Context::default();
        let artwork = Artwork::beside_executable();
        let mut studio = Studio::new(
            &eframe::CreationContext::_new_kittest(context.clone()),
            &artwork,
        );
        let mut frame = eframe::Frame::_new_kittest();
        studio.preferences.style = StudioStyle::RedAlert3;
        studio.mods = vec!["Surge".into()];
        studio.preferences.mod_name = "Surge".into();
        studio.live_log.push("Step 6: Compiling Static Data".into());
        theme::install(&context, StudioStyle::RedAlert3);

        let bounds = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(760.0, 570.0));
        let render = |studio: &mut Studio, frame: &mut eframe::Frame| {
            context.run(
                egui::RawInput {
                    screen_rect: Some(bounds),
                    ..Default::default()
                },
                |context| studio.update(context, frame),
            )
        };
        let label = |output: &egui::FullOutput, name| {
            output
                .shapes
                .iter()
                .find_map(|shape| {
                    if let egui::Shape::Text(text) = &shape.shape
                        && text.galley.text() == name
                    {
                        let rect = text.galley.rect.translate(text.pos.to_vec2());
                        assert!(shape.clip_rect.contains_rect(rect), "clipped {name}");
                        return Some(rect);
                    }
                    None
                })
                .unwrap_or_else(|| panic!("missing {name}"))
        };
        let log_backdrop =
            |output: &egui::FullOutput| {
                output.shapes.iter().any(|shape| matches!(
                &shape.shape,
                egui::Shape::Rect(rect) if rect.fill == context.style().visuals.extreme_bg_color
                    && rect.rect.width() > 270.0 && rect.rect.height() > 100.0
            ))
            };

        let output = render(&mut studio, &mut frame);
        let build = label(&output, "Build");
        assert!(build.bottom() < bounds.bottom());
        // The workspace and options panel contribute 18 and 17 points of left inset.
        let expected_center = 18.0 + 17.0 + RA3_BUILD_BUTTON_SIZE.x / 2.0;
        assert!(
            (build.center().x - expected_center).abs() <= 1.0,
            "{build:?}"
        );
        let clear = label(&output, "Clear Build Log");
        let cancel = label(&output, "Cancel");
        assert!(
            cancel.right() < clear.left() && (clear.center().y - cancel.center().y).abs() < 2.0
        );
        assert!(label(&output, "Documentation").right() <= label(&output, "⚙").left());
        assert!(log_backdrop(&output));
        studio.live_log.clear();
        assert!(!log_backdrop(&render(&mut studio, &mut frame)));
        if studio.red_alert_art().is_some() {
            let dropdown = output
                .shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    egui::Shape::Rect(rect) if rect.fill == egui::Color32::from_rgb(15, 5, 4) => {
                        Some(rect.rect)
                    }
                    _ => None,
                })
                .expect("RA3 mod dropdown");
            assert!((dropdown.width() - 234.0).abs() < 1.0, "{dropdown:?}");
        }

        studio.log_tab = LogTab::Settings;
        let output = render(&mut studio, &mut frame);
        label(&output, "Map Folders…");
        assert!(!output.shapes.iter().any(|shape| matches!(
            &shape.shape,
            egui::Shape::Text(text) if text.galley.text() == "Credits"
        )));
        let style = label(&output, "Style");
        let color_mode = label(&output, "Color Mode");
        let font_size = label(&output, "Font Size");
        assert!((color_mode.left() - style.left()).abs() <= 1.0);
        assert!((font_size.left() - style.left()).abs() <= 1.0);
        let default = label(&output, "Default");
        let selection = label(&output, "Red Alert 3");
        assert!(
            (style.center().y - default.center().y).abs() <= 1.0
                && default.right() < selection.left()
                && selection.left() - default.right() < 45.0
                && (default.center().y - selection.center().y).abs() <= 1.0,
            "Style {style:?}, Default {default:?}, Red Alert 3 {selection:?}"
        );

        for tab in [
            LogTab::Errors,
            LogTab::History,
            LogTab::Documentation,
            LogTab::Settings,
        ] {
            studio.log_tab = tab;
            let output = render(&mut studio, &mut frame);
            assert!(!output.shapes.iter().any(|shape| matches!(
                &shape.shape,
                egui::Shape::Text(text) if matches!(text.galley.text(), "Clear Build Log" | "Cancel")
            )));
        }

        let (finish, pending) = mpsc::channel();
        let (_, events) = mpsc::channel();
        studio.active = Some(ActiveBuild {
            worker: std::thread::spawn(move || {
                let _ = pending.recv();
                Ok(())
            }),
            events,
            cancel: Arc::new(build::Cancellation::default()),
            step: "Building Static Data",
            step_number: 6,
        });
        studio.log_tab = LogTab::Build;
        let output = render(&mut studio, &mut frame);
        let _ = finish.send(());
        studio
            .active
            .take()
            .unwrap()
            .worker
            .join()
            .unwrap()
            .unwrap();
        assert!(log_backdrop(&output));
    }

    #[test]
    fn both_styles_render_build_history_and_settings_in_light_and_dark() {
        let context = egui::Context::default();
        let artwork = Artwork::beside_executable();
        let mut studio = Studio::new(
            &eframe::CreationContext::_new_kittest(context.clone()),
            &artwork,
        );
        let mut frame = eframe::Frame::_new_kittest();
        studio.mods = vec!["Surge".into()];
        studio.preferences.mod_name = "Surge".into();
        studio.live_log.push("Step 6: Compiling static XML".into());
        for (style, style_name) in StudioStyle::OPTIONS {
            studio.preferences.style = style;
            theme::install(&context, style);
            for mode in [egui::Theme::Light, egui::Theme::Dark] {
                context.set_theme(mode);
                for tab in [
                    LogTab::Build,
                    LogTab::Errors,
                    LogTab::History,
                    LogTab::Documentation,
                    LogTab::Settings,
                ] {
                    studio.log_tab = tab;
                    let output = context.run(
                        egui::RawInput {
                            screen_rect: Some(egui::Rect::from_min_size(
                                egui::Pos2::ZERO,
                                egui::vec2(
                                    1130.0,
                                    if tab == LogTab::Documentation {
                                        2300.0
                                    } else {
                                        740.0
                                    },
                                ),
                            )),
                            ..Default::default()
                        },
                        |context| studio.update(context, &mut frame),
                    );
                    let labels: Vec<_> = output
                        .shapes
                        .iter()
                        .filter_map(|shape| {
                            if let egui::Shape::Text(text) = &shape.shape {
                                Some((text.galley.text(), text.pos))
                            } else {
                                None
                            }
                        })
                        .collect();
                    let position = |label| {
                        labels
                            .iter()
                            .find(|(text, _)| *text == label)
                            .unwrap_or_else(|| panic!("missing {label}"))
                            .1
                    };
                    let top = position("Clear Build & Session Caches");
                    assert!(position("Merge Assets").y < position("Fix Assets").y);
                    assert!(position("Fix Assets").y < position("Build Maps").y);
                    assert!(position("Include BIG Files").y < position("Create BIG Files").y);
                    assert!(position("Include BIG Files").y < position("Create Skudef Files").y);
                    let bottom = labels
                        .iter()
                        .find(|(text, _)| text.starts_with("Mod Version"))
                        .expect("mod version")
                        .1;
                    let history = position("Log History");
                    let documentation = position("Documentation");
                    let gear = position("⚙");
                    assert!(bottom.y > top.y && history.x > top.x && documentation.x > history.x);
                    assert!(
                        gear.x > 1050.0 && (gear.y - history.y).abs() <= 2.0,
                        "{style_name}: Settings {gear:?}, History {history:?}"
                    );
                    if style == StudioStyle::Default && tab == LogTab::Build {
                        assert!(history.y < 21.0);
                        let tab_label = position("Build Log");
                        let log_panel = output
                            .shapes
                            .iter()
                            .find_map(|shape| match &shape.shape {
                                egui::Shape::Rect(panel)
                                    if panel.rect.width() > 500.0
                                        && panel.rect.height() > 500.0
                                        && (18.0..=26.0).contains(&panel.rect.top()) =>
                                {
                                    Some(panel.rect)
                                }
                                _ => None,
                            })
                            .expect("outer log panel");
                        assert!(
                            (log_panel.bottom() - 740.0).abs() <= 2.0,
                            "Build Log panel should reach the bottom of the window: {log_panel:?}"
                        );
                        assert!(
                            output.shapes.iter().any(|shape| matches!(
                                &shape.shape,
                                egui::Shape::Rect(tab) if tab.rect.contains(tab_label)
                                    && (tab.rect.left() - log_panel.left()).abs() <= 1.0
                                    && (tab.rect.bottom() - log_panel.top()).abs() <= 1.0
                            )),
                            "Build Log tab should meet the left edge of the panel"
                        );
                        assert!(output.shapes.iter().any(|shape| matches!(
                            &shape.shape,
                            egui::Shape::Text(text) if text.galley.text() == "Clear Build & Session Caches"
                                && text.galley.rows.len() == 1
                                && shape.clip_rect.contains_rect(text.galley.rect.translate(text.pos.to_vec2()))
                        )), "Cache option should fit on one line");
                        let label = output
                            .shapes
                            .iter()
                            .find_map(|shape| match &shape.shape {
                                egui::Shape::Text(text) if text.galley.text() == "Build Mod" => {
                                    Some(text.galley.rect.translate(text.pos.to_vec2()))
                                }
                                _ => None,
                            })
                            .expect("Build Mod label");
                        assert!(
                            output.shapes.iter().any(|shape| matches!(
                                &shape.shape,
                                egui::Shape::Rect(button) if button.rect.width() > 170.0
                                    && (button.rect.height() - 30.0).abs() <= 2.0
                                    && (button.rect.center() - label.center()).length() <= 1.5
                            )),
                            "Build Mod label should be centered in the full-width button"
                        );
                        assert!(!labels.iter().any(|(text, _)| *text == "Save Build Log"));
                        let cancel = position("Cancel");
                        let clear = position("Clear Build Log");
                        assert!(cancel.y > 665.0 && cancel.x < history.x + 5.0);
                        assert!(
                            (105.0..140.0).contains(&(clear.x - cancel.x)),
                            "Cancel label {cancel:?}, Clear label {clear:?}"
                        );
                        assert!(output.shapes.iter().any(|shape| matches!(
                            &shape.shape,
                            egui::Shape::Rect(rect) if rect.fill == egui::Color32::from_rgb(0, 120, 215) && rect.rect.width() == 13.0
                        )));
                        position("Search...");
                    }
                    if tab == LogTab::Settings {
                        assert!(labels.iter().any(|(text, _)| *text == "Light"));
                        assert!(labels.iter().any(|(text, _)| *text == "Dark"));
                        assert!(!labels.iter().any(|(text, _)| *text == "Credits"));
                        if style == StudioStyle::RedAlert3 {
                            let version = labels
                                .iter()
                                .find(|(text, _)| text.starts_with("Version: "))
                                .expect("update panel version")
                                .1;
                            let check = position("Check for Updates");
                            assert!((version.y - check.y).abs() <= 1.0);
                        }
                    }
                    if tab == LogTab::History {
                        let save = position("Save Build Log");
                        let delete = position("Delete Saved Log");
                        assert!(position("Search...").y < delete.y);
                        assert!(save.x < delete.x && (save.y - delete.y).abs() <= 2.0);
                    }
                    if style == StudioStyle::RedAlert3 && tab == LogTab::Errors {
                        let label_x = position("Critical Errors (0)").x;
                        for (symbol, label) in [
                            ("✖", "Critical Errors (0)"),
                            ("⚠", "Errors (0)"),
                            ("ℹ", "Warnings (0)"),
                        ] {
                            let icon = position(symbol);
                            let text = position(label);
                            assert!((icon.y - text.y).abs() <= 1.0, "{icon:?} {text:?}");
                            assert!((text.x - label_x).abs() <= 1.0);
                            assert!((14.0..=26.0).contains(&(text.x - icon.x)));
                        }
                    }
                    if tab == LogTab::Documentation {
                        let heading = |label| {
                            labels
                                .iter()
                                .rfind(|(text, _)| *text == label)
                                .unwrap_or_else(|| panic!("missing {label}"))
                                .1
                                .y
                        };
                        let ordered = [
                            "Compiling Mods",
                            "Clear Build & Session Caches",
                            "Clear Built Mod",
                            "Build AptUI",
                            "Build Global Data",
                            "Build Static Data",
                            "Merge Assets",
                            "Fix Assets",
                            "Build Maps",
                            "Include BIG Files",
                            "Create BIG Files",
                            "Create Skudef Files",
                            "Show Detailed Buildlog",
                            "Launch Game After Build",
                            "Mod Version",
                            "Map Version",
                            "Credits",
                        ];
                        assert!(
                            ordered
                                .windows(2)
                                .all(|pair| heading(pair[0]) < heading(pair[1]))
                        );
                    }
                }
            }
        }
    }
}
