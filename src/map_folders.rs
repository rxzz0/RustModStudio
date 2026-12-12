use eframe::egui;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_FOLDERS: usize = 3;

pub struct MapFolders {
    mod_directory: PathBuf,
    config: PathBuf,
    original: String,
    text: String,
    error: Option<String>,
}

impl MapFolders {
    pub fn open(mod_directory: PathBuf) -> io::Result<Self> {
        let config = mod_directory.join("mapdir.toml");
        let original = read_config(&config)?;
        let text = original.trim_start_matches('\u{feff}').to_owned();
        Ok(Self {
            mod_directory,
            config,
            original,
            text,
            error: None,
        })
    }

    pub fn show(&mut self, context: &egui::Context, frame: &eframe::Frame) -> bool {
        let dialog = egui::Modal::new(egui::Id::new("map folders")).show(context, |ui| {
            ui.set_width(470.0);
            ui.heading("Map folders");
            ui.label(
                "Enter up to three paths, one per line. The first folder wins for duplicate maps.",
            );
            ui.add(
                egui::TextEdit::multiline(&mut self.text)
                    .hint_text("Default: Misc/Data/Maps/Official")
                    .desired_rows(3)
                    .desired_width(f32::INFINITY),
            );
            #[cfg(windows)]
            if ui
                .add_enabled(
                    entries(&self.text).count() < MAX_FOLDERS,
                    egui::Button::new("Add folder…"),
                )
                .clicked()
                && let Err(error) = self.browse(frame)
            {
                self.error = Some(error.to_string());
            }
            #[cfg(not(windows))]
            let _ = frame;
            if let Some(error) = &self.error {
                ui.colored_label(ui.visuals().error_fg_color, error);
            }
            ui.horizontal(|ui| {
                if ui.button("Save").clicked() {
                    match self.save() {
                        Ok(()) => return true,
                        Err(error) => self.error = Some(error.to_string()),
                    }
                }
                ui.button("Cancel").clicked()
            })
            .inner
        });
        dialog.inner || dialog.should_close()
    }

    #[cfg(windows)]
    fn browse(&mut self, frame: &eframe::Frame) -> io::Result<()> {
        if let Some(folder) = crate::shell_dialog::pick_folder(frame, &self.mod_directory)? {
            let folder = folder
                .to_str()
                .ok_or_else(|| io::Error::other("The folder path cannot be saved as UTF-8."))?;
            if !self.text.is_empty() && !self.text.ends_with('\n') {
                self.text.push('\n');
            }
            self.text.push_str(folder);
            self.text.push('\n');
            self.error = None;
        }
        Ok(())
    }

    fn save(&self) -> io::Result<()> {
        if self.text == self.original.trim_start_matches('\u{feff}') {
            return Ok(());
        }
        for (index, entry) in entries(&self.text).enumerate() {
            if index == MAX_FOLDERS {
                return Err(io::Error::other("Choose up to three map folders."));
            }
            let path = Path::new(entry);
            if !path.is_absolute()
                && (entry.contains(':')
                    || !path
                        .components()
                        .all(|part| matches!(part, Component::Normal(_))))
            {
                return Err(io::Error::other(format!(
                    "Enter a full path or a path relative to the mod folder for {entry}."
                )));
            }
            if !self.mod_directory.join(path).is_dir() {
                return Err(io::Error::other(format!(
                    "Map folder could not be opened at {entry}."
                )));
            }
        }
        if read_config(&self.config)? != self.original {
            return Err(io::Error::other(
                "mapdir.toml changed on disk. Reopen Map folders to reload it.",
            ));
        }
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let temporary = self
            .mod_directory
            .join(format!(".mapdir-{}-{nonce}.tmp", std::process::id()));
        let mut file = File::create_new(&temporary)?;
        let result = file.write_all(self.text.as_bytes());
        drop(file);
        let result = result.and_then(|()| fs::rename(&temporary, &self.config));
        if result.is_err() {
            let _ = fs::remove_file(temporary);
        }
        result
    }
}

fn read_config(config: &Path) -> io::Result<String> {
    match fs::read_to_string(config) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(String::new()),
        result => result,
    }
}

fn entries(text: &str) -> impl Iterator<Item = &str> {
    text.lines().map(str::trim).filter(|line| !line.is_empty())
}
