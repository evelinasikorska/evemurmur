#![windows_subsystem = "windows"]

mod audio;

use audio::{Devices, Endpoint, Monitor};
use eframe::egui::{self, Color32, RichText};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

const TITLE: &str = "Eve's Murmur";
const BACKGROUND: Color32 = Color32::from_rgb(20, 20, 29);
const SURFACE: Color32 = Color32::from_rgb(31, 32, 46);
const BORDER: Color32 = Color32::from_rgb(88, 89, 113);
const TEXT: Color32 = Color32::from_rgb(241, 240, 248);
const MUTED: Color32 = Color32::from_rgb(174, 175, 195);
const ACCENT: Color32 = Color32::from_rgb(194, 180, 255);
const ACTIVE: Color32 = Color32::from_rgb(134, 224, 185);
const WARNING: Color32 = Color32::from_rgb(255, 176, 173);

#[derive(Deserialize, Serialize)]
#[serde(default)]
struct Settings {
    input: Option<String>,
    output: Option<String>,
    volume: usize,
    muted: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            input: None,
            output: None,
            volume: 45,
            muted: false,
        }
    }
}

impl Settings {
    fn path() -> Option<PathBuf> {
        Some(
            PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
                .join(TITLE)
                .join("settings.json"),
        )
    }

    fn load() -> Self {
        Self::path()
            .and_then(|path| fs::read(path).ok())
            .or_else(|| {
                let legacy = PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
                    .join("Voice Monitor/settings.json");
                fs::read(legacy).ok()
            })
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    fn save(&self) -> Option<()> {
        let path = Self::path()?;
        fs::create_dir_all(path.parent()?).ok()?;
        let temporary = path.with_extension(format!("{}.tmp", std::process::id()));
        fs::write(&temporary, serde_json::to_vec_pretty(self).ok()?).ok()?;
        fs::rename(temporary, path).ok()
    }
}

struct App {
    settings: Settings,
    devices: Option<Devices>,
    monitor: Option<Monitor>,
    output_test: Option<(Monitor, Instant)>,
    level: f32,
    error: Option<String>,
}

impl App {
    fn new(context: &egui::Context) -> Self {
        if let Some(windows) = std::env::var_os("WINDIR") {
            let font = PathBuf::from(windows).join("Fonts/segoeui.ttf");
            if let Ok(bytes) = fs::read(font) {
                let mut fonts = egui::FontDefinitions::default();
                fonts
                    .font_data
                    .insert("Segoe UI".into(), egui::FontData::from_owned(bytes).into());
                fonts
                    .families
                    .entry(egui::FontFamily::Proportional)
                    .or_default()
                    .insert(0, "Segoe UI".into());
                context.set_fonts(fonts);
            }
        }
        context.set_theme(egui::Theme::Dark);
        context.global_style_mut(|style| {
            style.spacing.item_spacing = egui::vec2(10.0, 8.0);
            style.spacing.button_padding = egui::vec2(12.0, 6.0);
            style.spacing.interact_size.y = 31.0;
            style.visuals.panel_fill = BACKGROUND;
            style.visuals.window_fill = SURFACE;
            style.visuals.extreme_bg_color = BACKGROUND;
            style.visuals.override_text_color = Some(TEXT);
            style.visuals.selection.bg_fill = Color32::from_rgb(82, 68, 130);
            style.visuals.selection.stroke.color = ACCENT;
            let widgets = &mut style.visuals.widgets;
            widgets.inactive.bg_fill = SURFACE;
            widgets.inactive.weak_bg_fill = SURFACE;
            widgets.inactive.bg_stroke = egui::Stroke::new(1.0_f32, BORDER);
            widgets.hovered.bg_fill = Color32::from_rgb(47, 46, 66);
            widgets.hovered.weak_bg_fill = widgets.hovered.bg_fill;
            widgets.hovered.bg_stroke.color = ACCENT;
            widgets.active.bg_fill = Color32::from_rgb(61, 53, 88);
            widgets.active.weak_bg_fill = widgets.active.bg_fill;
            widgets.active.bg_stroke.color = ACCENT;
        });

        let mut app = Self {
            settings: Settings::load(),
            devices: None,
            monitor: None,
            output_test: None,
            level: 0.0,
            error: None,
        };
        app.settings.volume = app.settings.volume.min(100);
        app.refresh();
        app
    }

    fn refresh(&mut self) {
        match Devices::scan() {
            Ok(devices) => {
                if endpoint(&devices.inputs, &self.settings.input).is_none() {
                    self.settings.input = devices.default_input.clone();
                }
                self.devices = Some(devices);
                self.error = None;
            }
            Err(error) => self.error = Some(error),
        }
    }

    fn start_monitor(&mut self) {
        let Some(devices) = &self.devices else { return };
        let (Some(input), Some(output)) = (
            endpoint(&devices.inputs, &self.settings.input),
            endpoint(&devices.outputs, &self.settings.output),
        ) else {
            return;
        };
        match Monitor::start(input, output, self.settings.volume, self.settings.muted) {
            Ok(monitor) => {
                self.monitor = Some(monitor);
                self.error = None;
            }
            Err(error) => self.error = Some(error),
        }
    }

    fn test_output(&mut self) {
        let Some(output) = self
            .devices
            .as_ref()
            .and_then(|d| endpoint(&d.outputs, &self.settings.output))
        else {
            return;
        };
        match Monitor::start_output_test(output) {
            Ok(test) => {
                self.output_test = Some((test, Instant::now()));
                self.error = None;
            }
            Err(error) => self.error = Some(error),
        }
    }

    fn update_audio(&mut self, context: &egui::Context) {
        if let Some(monitor) = &self.monitor {
            if let Some(error) = monitor.take_failure() {
                self.error = Some(error);
                self.monitor = None;
                self.level = 0.0;
            } else {
                self.level = monitor.take_peak().sqrt().max(self.level * 0.83);
                context.request_repaint_after(Duration::from_millis(33));
            }
        }
        if let Some((test, started)) = &self.output_test {
            if let Some(error) = test.take_failure() {
                self.error = Some(error);
                self.output_test = None;
            } else if started.elapsed() >= Duration::from_millis(620) {
                self.output_test = None;
            } else {
                context.request_repaint_after(Duration::from_millis(33));
            }
        }
    }
}

impl Drop for App {
    fn drop(&mut self) {
        self.settings.save();
    }
}

impl eframe::App for App {
    fn ui(&mut self, root: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.update_audio(root.ctx());
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(BACKGROUND).inner_margin(18))
            .show_inside(root, |ui| {
                let running = self.monitor.is_some();
                let testing = self.output_test.is_some();
                let idle = !running && !testing;
                let (status, tone) = if testing {
                    ("Playing test tone", ACCENT)
                } else if running && self.settings.muted {
                    ("Output muted", ACCENT)
                } else if running {
                    ("Monitoring on", ACTIVE)
                } else {
                    ("Monitoring off", MUTED)
                };
                ui.horizontal(|ui| {
                    let (dot, _) =
                        ui.allocate_exact_size(egui::vec2(9.0, 9.0), egui::Sense::hover());
                    ui.painter().circle_filled(dot.center(), 3.5, tone);
                    ui.label(RichText::new(status).size(15.0).strong().color(tone));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add_enabled(idle, egui::Button::new("Refresh devices"))
                            .clicked()
                        {
                            self.refresh();
                        }
                    });
                });

                let (inputs, outputs) = self
                    .devices
                    .as_ref()
                    .map(|d| (d.inputs.as_slice(), d.outputs.as_slice()))
                    .unwrap_or_default();
                ui.add_enabled_ui(idle, |ui| {
                    if picker(
                        ui,
                        "Microphone",
                        "Choose a microphone",
                        inputs,
                        &mut self.settings.input,
                    ) | picker(
                        ui,
                        "Output device",
                        "Choose your headphones",
                        outputs,
                        &mut self.settings.output,
                    ) {
                        self.error = None;
                    }
                });

                ui.add_space(6.0);
                egui::Frame::new()
                    .fill(SURFACE)
                    .corner_radius(9)
                    .inner_margin(12)
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Monitoring volume").strong());
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.checkbox(&mut self.settings.muted, "Mute output");
                                },
                            );
                        });
                        ui.spacing_mut().slider_width = (ui.available_width() - 56.0).max(130.0);
                        ui.style_mut().visuals.widgets.inactive.bg_fill = BORDER;
                        ui.add(
                            egui::Slider::new(&mut self.settings.volume, 0..=100)
                                .suffix("%")
                                .handle_shape(egui::style::HandleShape::Circle)
                                .trailing_fill(true),
                        )
                        .on_hover_text("Adjust headphone playback volume");
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Mic level").color(MUTED));
                            ui.add(
                                egui::ProgressBar::new(self.level)
                                    .fill(ACTIVE)
                                    .desired_height(7.0),
                            );
                        });
                    });

                if let Some(monitor) = &self.monitor {
                    monitor.set_volume(self.settings.volume, self.settings.muted);
                }

                let can_output = endpoint(outputs, &self.settings.output).is_some();
                let can_start = can_output && endpoint(inputs, &self.settings.input).is_some();
                ui.add_space(5.0);
                ui.horizontal(|ui| {
                    let caption = if running {
                        "Stop monitoring"
                    } else {
                        "Start monitoring"
                    };
                    let primary =
                        egui::Button::new(RichText::new(caption).strong().color(BACKGROUND))
                            .fill(ACCENT)
                            .min_size(egui::vec2(155.0, 40.0));
                    if ui
                        .add_enabled(running || (idle && can_start), primary)
                        .clicked()
                    {
                        if running {
                            self.monitor = None;
                            self.level = 0.0;
                        } else {
                            self.start_monitor();
                        }
                    }
                    if ui
                        .add_enabled(
                            idle && can_output,
                            egui::Button::new("Test output").min_size(egui::vec2(108.0, 40.0)),
                        )
                        .on_hover_text("Play a short tone through the selected output")
                        .clicked()
                    {
                        self.test_output();
                    }
                });
                if let Some(error) = &self.error {
                    ui.add(egui::Label::new(RichText::new(error).color(WARNING)).truncate())
                        .on_hover_text(error);
                }
            });
    }
}

fn endpoint<'a>(devices: &'a [Endpoint], selected: &Option<String>) -> Option<&'a Endpoint> {
    devices
        .iter()
        .find(|device| Some(&device.id) == selected.as_ref())
}

fn picker(
    ui: &mut egui::Ui,
    label: &str,
    empty: &str,
    devices: &[Endpoint],
    selected: &mut Option<String>,
) -> bool {
    let label_id = ui.label(RichText::new(label).strong().size(14.0)).id;
    let current = endpoint(devices, selected).map_or(empty, |device| &device.name);
    let mut changed = false;
    egui::ComboBox::from_id_salt(label)
        .width(ui.available_width())
        .truncate()
        .selected_text(current)
        .show_ui(ui, |ui| {
            for device in devices {
                if ui
                    .selectable_label(selected.as_ref() == Some(&device.id), &device.name)
                    .clicked()
                {
                    *selected = Some(device.id.clone());
                    changed = true;
                }
            }
        })
        .response
        .labelled_by(label_id);
    changed
}

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([448.0, 435.0])
            .with_resizable(false),
        centered: true,
        ..Default::default()
    };
    eframe::run_native(
        TITLE,
        options,
        Box::new(|context| Ok(Box::new(App::new(&context.egui_ctx)))),
    )
}
