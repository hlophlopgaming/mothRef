// SPDX-License-Identifier: GPL-3.0-or-later
//! Export, the image pickers and opening originals elsewhere.
use super::*;
impl App {
    /// Whether an action of this area is available once its [`Gate`] is passed.
    pub(super) fn export_enabled(&self, action: Action) -> bool {
        use Action::*;
        let board = &self.workspace.board;
        let export_ready =
            self.window.export_picker.is_none() && board.idle() && !board.file.exporting;
        let region_valid = !self.tools.export.crop || self.tools.export.region.valid();
        let selection_only = self.export_selection_only();
        let single_image = || {
            self.workspace.board.idle()
                && self.workspace.board.selection.len() == 1
                && self.workspace.board.selection.iter().any(|id| {
                    self.workspace
                        .board
                        .scene
                        .get(*id)
                        .is_some_and(|i| i.blob().is_some())
                })
        };
        match action {
            ExportScene => export_ready && region_valid && !board.scene.is_empty(),
            ExportSelection => {
                export_ready
                    && region_valid
                    && board.selection.iter().any(|id| {
                        board
                            .scene
                            .get(*id)
                            .is_some_and(|item| has_export_item(&board.scene, item, false))
                    })
            }
            ExportEditedImages | ExportOriginals | ExportZip => {
                export_ready
                    && if selection_only {
                        board.selection.iter().any(|id| {
                            board
                                .scene
                                .get(*id)
                                .is_some_and(|item| has_export_item(&board.scene, item, true))
                        })
                    } else {
                        board.image_count != 0
                    }
            }
            ExportOriginal | ExportEditedImage => export_ready && single_image(),
            CopyImage | OpenOriginal | OpenSource | ColorGamut => single_image(),
            GamutWindows | GamutCells | GamutShares | GamutSortShare | GamutSortWarm
            | GamutSortLight | GamutSortHue | GamutSortSaturation => {
                let board = &self.workspace.board;
                board.selection.iter().any(|id| {
                    board
                        .scene
                        .get(*id)
                        .is_some_and(|item| item.gamut().is_some())
                })
            }
            // Only cards whose image is still on the board can be measured again.
            GamutRefresh => {
                let board = &self.workspace.board;
                board.idle()
                    && board.selection.iter().any(|id| {
                        board
                            .scene
                            .get(*id)
                            .and_then(|item| item.gamut())
                            .and_then(|gamut| gamut.image)
                            .is_some_and(|image| board.scene.get(image).is_some())
                    })
            }
            // The system picker, where there is one (the desktop portal, macOS).
            PickScreen => self.shell.window.as_ref().is_some_and(|window| {
                moth_platform::screen_color::capabilities(window).interactive
            }),
            _ => self.workspace.board.idle() && !self.workspace.board.scene.is_empty(),
        }
    }
    /// Runs an action of this area; `None` when it finished without an intent.
    pub(super) fn run_export(
        &mut self,
        action: Action,
        _event_loop: &ActiveEventLoop,
    ) -> Option<Intent> {
        use Action::*;
        let items = Self::selected_items(&self.workspace.board, action);
        let intent = match action {
            Export => {
                self.workspace.board.notices.export_message = None;
                self.tools.export.open = true;
                self.tools.export.selection_only = !self.workspace.board.selection.is_empty();
                return None;
            }
            SampleColor => {
                self.workspace.board.notices.export_message = None;
                self.tool = super::gesture::Tool::PickColor;
                self.tools.pickers.open = true;
                return None;
            }
            PickScreen => {
                self.pick_from_screen();
                return None;
            }
            CoordinatePicker => {
                self.workspace.board.notices.export_message = None;
                self.tool = super::gesture::Tool::PickInfo;
                self.tools.pickers.open = true;
                return None;
            }
            OpenOriginal => {
                let [item] = items.as_slice() else {
                    return None;
                };
                self.tools.viewer = Some(super::super::tools::ViewerNotice::new());
                Intent::Export(moth_platform::export::Target::Viewer(item.id))
            }
            ColorGamut => {
                let [item] = items.as_slice() else {
                    return None;
                };
                let id = item.id;
                self.tools.gamut.open = true;
                self.tools.gamut.image = Some(id);
                self.workspace.board.notices.gamut = None;
                Intent::Export(moth_platform::export::Target::Gamut {
                    image: id,
                    card: None,
                })
            }
            GamutRefresh => {
                let board = &self.workspace.board;
                let requests: Vec<_> = board
                    .selection
                    .iter()
                    .filter_map(|id| {
                        let image = board.scene.get(*id)?.gamut()?.image?;
                        board.scene.get(image)?;
                        Some(moth_platform::boards::Request::Export(
                            moth_platform::export::Target::Gamut {
                                image,
                                card: Some(*id),
                            },
                        ))
                    })
                    .collect();
                for request in requests {
                    self.workspace.persist(request);
                }
                return None;
            }
            GamutWindows | GamutCells | GamutShares | GamutSortShare | GamutSortWarm
            | GamutSortLight | GamutSortHue | GamutSortSaturation => {
                let (view, sort) = match action {
                    GamutWindows => (Some(0), None),
                    GamutCells => (Some(1), None),
                    GamutShares => (Some(2), None),
                    GamutSortShare => (None, Some(0)),
                    GamutSortWarm => (None, Some(1)),
                    GamutSortLight => (None, Some(2)),
                    GamutSortHue => (None, Some(3)),
                    _ => (None, Some(4)),
                };
                let board = &self.workspace.board;
                let mut commands = Vec::new();
                for id in &board.selection {
                    let Some(item) = board.scene.get(*id) else {
                        continue;
                    };
                    let Some(gamut) = item.gamut() else {
                        continue;
                    };
                    let mut changed = gamut.clone();
                    changed.view = view.unwrap_or(gamut.view);
                    changed.sort = sort.unwrap_or(gamut.sort);
                    if changed == *gamut {
                        continue;
                    }
                    let mut replacement = item.clone();
                    replacement.content = moth_scene::Content::Gamut(Box::new(changed));
                    commands.extend([
                        moth_scene::Command::Remove(item.id),
                        moth_scene::Command::Insert(replacement),
                    ]);
                }
                if commands.is_empty() {
                    return None;
                }
                Intent::Commands(commands)
            }
            OpenSource => {
                let [item] = items.as_slice() else {
                    return None;
                };
                Intent::Export(moth_platform::export::Target::Source(item.id))
            }
            CopyImage => {
                let [item] = items.as_slice() else {
                    return None;
                };
                Intent::Export(moth_platform::export::Target::Clipboard(item.id))
            }
            ExportScene | ExportSelection | ExportEditedImage | ExportEditedImages
            | ExportOriginal | ExportOriginals | ExportZip => {
                use super::super::tools::PendingExport;
                let pending = match action {
                    ExportEditedImage => {
                        let [item] = items.as_slice() else {
                            return None;
                        };
                        PendingExport::Scene {
                            selection: true,
                            image_name: Some(item.name.clone()),
                            ids: vec![item.id],
                            region: None,
                            side: self.tools.export.side,
                            with_overlays: true,
                        }
                    }
                    ExportOriginal => {
                        let [item] = items.as_slice() else {
                            return None;
                        };
                        PendingExport::Original(item.id, item.name.clone())
                    }
                    ExportEditedImages | ExportOriginals | ExportZip => {
                        let ids = if self.export_selection_only() {
                            self.workspace.board.selection.iter().copied().collect()
                        } else {
                            Vec::new()
                        };
                        match action {
                            ExportEditedImages => PendingExport::EditedImages {
                                ids,
                                side: self.tools.export.side,
                                with_overlays: self.tools.export.with_overlays,
                                format: self.tools.export.image_format,
                            },
                            ExportOriginals => PendingExport::Originals(ids),
                            _ => PendingExport::Archive(ids),
                        }
                    }
                    _ => PendingExport::Scene {
                        selection: action == ExportSelection,
                        image_name: None,
                        ids: if action == ExportSelection {
                            items.iter().map(|i| i.id).collect()
                        } else {
                            Vec::new()
                        },
                        region: self.tools.export.crop.then_some(self.tools.export.region),
                        side: self.tools.export.side,
                        with_overlays: self.tools.export.with_overlays,
                    },
                };
                self.choose_export_path(pending);
                return None;
            }
            _ => return None,
        };
        Some(intent)
    }
    fn export_selection_only(&self) -> bool {
        if self.tools.export.open {
            self.tools.export.selection_only
        } else {
            !self.workspace.board.selection.is_empty()
        }
    }

    /// Asks where to export with the system "Save as" dialog, on its own thread like
    /// the board save dialog; [`Self::picked_export_path`] sends the export once it answers.
    fn choose_export_path(&mut self, pending: super::super::tools::PendingExport) {
        if self.window.export_picker.is_some() {
            return;
        }
        let Some(window) = self.shell.window.clone() else {
            return;
        };
        self.workspace.board.notices.export_message = None;
        let title = self.workspace.board.title().replace(['/', '\\'], "-");
        let dialog = pending.dialog(&title).set_parent(window.as_ref());
        let (send, receive) = crossbeam_channel::bounded(1);
        let wake = self.shell.wake();
        let confirm_title = moth_ui::text(moth_ui::Text::ExportReplaceTitle);
        let confirm_body = moth_ui::text(moth_ui::Text::ExportReplaceBody);
        match std::thread::Builder::new()
            .name("export-picker".into())
            .spawn(move || {
                let target = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    let chosen = dialog.save_file()?;
                    let destination = pending.destination(chosen.clone());
                    let overwrite =
                        !pending.is_directory() && std::fs::symlink_metadata(&destination).is_ok();
                    // The native save dialog confirms the exact path it returns. If the
                    // export appends an extension, confirm that different path explicitly.
                    if overwrite
                        && chosen != destination
                        && rfd::MessageDialog::new()
                            .set_parent(window.as_ref())
                            .set_title(confirm_title)
                            .set_description(format!("{confirm_body}\n{}", destination.display()))
                            .set_buttons(rfd::MessageButtons::YesNo)
                            .show()
                            != rfd::MessageDialogResult::Yes
                    {
                        return None;
                    }
                    Some(pending.target(destination, overwrite))
                }))
                .unwrap_or_else(|_| {
                    tracing::error!("native export dialog panicked");
                    None
                });
                let _ = send.send(target);
                wake();
            }) {
            Ok(_) => self.window.export_picker = Some((receive, self.workspace.board.ui_id())),
            Err(error) => self.workspace.board.notices.message = error.to_string().into(),
        }
    }

    /// The export dialog answered: export there, or do nothing when it was closed.
    pub(in crate::app) fn picked_export_path(&mut self, event_loop: &ActiveEventLoop) {
        let Some((receive, board)) = &self.window.export_picker else {
            return;
        };
        let target = match receive.try_recv() {
            Ok(target) => target,
            Err(crossbeam_channel::TryRecvError::Empty) => return,
            Err(crossbeam_channel::TryRecvError::Disconnected) => {
                tracing::error!("export dialog disconnected before returning a result");
                None
            }
        };
        let same_board = *board == self.workspace.board.ui_id();
        self.window.export_picker = None;
        if same_board && let Some(target) = target {
            self.apply(Intent::Export(target), event_loop);
        }
    }
}

fn has_export_item(scene: &moth_scene::Scene, item: &moth_scene::Item, image_only: bool) -> bool {
    if item.is_group() {
        scene
            .children(item.id)
            .any(|child| has_export_item(scene, child, image_only))
    } else {
        !image_only || item.blob().is_some()
    }
}
