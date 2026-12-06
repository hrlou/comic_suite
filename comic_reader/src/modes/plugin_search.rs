//! Search view for an installed content plugin.

use crate::plugins::{PluginManager, PluginMetadata, PluginSearchResult};
use std::sync::mpsc::{self, Receiver, TryRecvError};

pub(crate) struct PluginSearchMode {
    plugin: PluginMetadata,
    manager: PluginManager,
    pub(crate) query: String,
    results: Vec<PluginSearchResult>,
    pending: Option<Receiver<Result<Vec<PluginSearchResult>, String>>>,
    error: Option<String>,
}

pub(crate) enum PluginSearchAction {
    None,
    Back,
    Open {
        plugin: PluginMetadata,
        result: PluginSearchResult,
    },
}

impl PluginSearchMode {
    pub(crate) fn new(plugin: PluginMetadata, manager: PluginManager) -> Self {
        Self {
            plugin,
            manager,
            query: String::new(),
            results: Vec::new(),
            pending: None,
            error: None,
        }
    }

    fn search(&mut self, ctx: &egui::Context) {
        let query = self.query.trim().to_owned();
        if query.is_empty() || self.pending.is_some() {
            return;
        }
        let plugin = self.plugin.clone();
        let manager = self.manager.clone();
        let (sender, receiver) = mpsc::channel();
        let repaint = ctx.clone();
        std::thread::spawn(move || {
            let result = manager.search(&plugin, &query);
            let _ = sender.send(result);
            repaint.request_repaint();
        });
        self.results.clear();
        self.error = None;
        self.pending = Some(receiver);
    }

    pub(crate) fn show(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) -> PluginSearchAction {
        let mut action = PluginSearchAction::None;
        if let Some(receiver) = &self.pending {
            match receiver.try_recv() {
                Ok(Ok(results)) => {
                    if results.len() == 1 {
                        action = PluginSearchAction::Open {
                            plugin: self.plugin.clone(),
                            result: results[0].clone(),
                        };
                    }
                    self.results = results;
                    self.pending = None;
                }
                Ok(Err(error)) => {
                    self.error = Some(error);
                    self.pending = None;
                }
                Err(TryRecvError::Disconnected) => {
                    self.error = Some("Plugin search task stopped unexpectedly.".to_owned());
                    self.pending = None;
                }
                Err(TryRecvError::Empty) => {}
            }
        }

        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                if ui.button("Back").clicked() {
                    action = PluginSearchAction::Back;
                }
                ui.heading(&self.plugin.name);
                ui.weak(format!("v{}", self.plugin.version));
            });
            ui.separator();
            let response = ui.text_edit_singleline(&mut self.query);
            let submit =
                response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
            if (ui.button("Search").clicked() || submit) && self.pending.is_none() {
                self.search(ctx);
            }
            if self.pending.is_some() {
                ui.spinner();
                ui.label("Searching...");
            }
            if let Some(error) = &self.error {
                ui.colored_label(ui.visuals().error_fg_color, error);
            }
            for result in &self.results {
                if ui
                    .selectable_label(false, format!("{}\n{}", result.title, result.image_url))
                    .clicked()
                {
                    action = PluginSearchAction::Open {
                        plugin: self.plugin.clone(),
                        result: result.clone(),
                    };
                }
            }
        });
        action
    }
}
