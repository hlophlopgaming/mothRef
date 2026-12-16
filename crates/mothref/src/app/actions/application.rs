// SPDX-License-Identifier: GPL-3.0-or-later
//! Application-wide actions: files and tabs, settings, help and the disk cache.
use super::*;
impl App {
    /// Whether an action of this area is available once its [`Gate`] is passed.
    pub(super) fn application_enabled(&self, action: Action) -> bool {
        use Action::*;
        match action {
            ShellIntegration => matches!(
                moth_platform::Desktop.shell_integration(),
                moth_platform::ShellIntegration::Missing | moth_platform::ShellIntegration::Pending
            ),
            ClearDiskCache => {
                !self.diagnostics.disk_cache_busy && !self.diagnostics.clear_disk_cache
            }
            OpenBackup => {
                self.workspace.library && self.library_screen.catalog.backup_target.is_some()
            }
            Save => self.workspace.board.idle(),
            ZipFiles | PdfFiles => !self.workspace.board.locked,
            PdfAdd => self
                .workspace
                .pdf
                .as_ref()
                .is_some_and(pdf::Picker::can_add),
            PdfAll | PdfNone => self
                .workspace
                .pdf
                .as_ref()
                .is_some_and(|picker| picker.original.is_some()),
            PdfCancel => self.workspace.pdf.is_some(),
            UpdateDownload | UpdateInstall | UpdateLater | UpdateSkip | UpdateWhatsNew
            | UpdateShowOffer => self.updates.enabled(action),
            _ => true,
        }
    }
    /// Runs an action of this area; `None` when it finished without an intent.
    pub(super) fn run_application(
        &mut self,
        action: Action,
        _event_loop: &ActiveEventLoop,
    ) -> Option<Intent> {
        use Action::*;
        let intent = match action {
            Palette => {
                self.cancel_drag();
                self.shortcuts.open_palette();
                return None;
            }
            Shortcuts => {
                self.cancel_drag();
                self.shortcuts.open_cheatsheet();
                return None;
            }
            BindingSettings => {
                self.cancel_drag();
                self.shortcuts.open_settings();
                return None;
            }
            Settings => {
                self.cancel_drag();
                self.settings_window.open = !self.settings_window.open;
                return None;
            }
            CloseWindow => Intent::CloseWindow,
            UpdateDownload | UpdateInstall | UpdateLater | UpdateSkip | UpdateWhatsNew
            | UpdateShowOffer => {
                self.update_action(action);
                return None;
            }
            ClearDiskCache => {
                self.diagnostics.clear_disk_cache = true;
                return None;
            }
            ShellIntegration => {
                moth_platform::Desktop.install_shell_integration();
                self.workspace.board.notices.message =
                    moth_ui::Text::ShellIntegrationInstalling.into();
                return None;
            }
            New => Intent::New,
            OpenBackup => Intent::Library(moth_platform::library::Request::OpenBackup(
                self.library_screen.catalog.backup_target.take()?,
            )),
            Open => Intent::Open,
            Images => Intent::Images,
            PdfFiles => Intent::PdfFiles,
            ZipFiles => Intent::ZipFiles,
            PdfAdd | PdfAll | PdfNone | PdfCancel => {
                let answer = match action {
                    PdfAdd => pdf::Answer::Add,
                    PdfAll => pdf::Answer::All,
                    PdfNone => pdf::Answer::None,
                    _ => pdf::Answer::Cancel,
                };
                self.workspace.pdf_answer(answer, self.image_format());
                return None;
            }
            Save => Intent::Save,
            Library => Intent::Home,
            CloseTab => Intent::CloseTab(0),
            NextTab => {
                if !self.workspace.tabs.is_empty() {
                    self.activate(1);
                }
                return None;
            }
            _ => return None,
        };
        Some(intent)
    }
}
