// SPDX-License-Identifier: GPL-3.0-or-later
use super::{arrange, *};
use moth_platform::{DesktopStorage, pdf::Document as Pdf};
use std::path::{Path, PathBuf};
use std::{
    collections::{BTreeSet, HashMap, HashSet, VecDeque},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

pub(super) fn zip_images(path: &Path) -> std::io::Result<(moth_platform::ZipImages, Vec<String>)> {
    let (archive, mut names) = moth_platform::ZipImages::open(path)?;
    names.sort_by(|a, b| arrange::natural(a, b));
    Ok((archive, names))
}

pub(super) enum Selection {
    Pdf(Original),
    Zip(PathBuf, Arc<Vec<String>>),
}

impl Selection {
    fn len(&self) -> usize {
        match self {
            Self::Pdf(original) => original.pages.len(),
            Self::Zip(_, names) => names.len(),
        }
    }
}

enum Preview {
    Opened(Selection),
    Page(usize, moth_io::Mip),
    Unavailable(usize),
    Failed,
}

pub(super) enum Answer {
    Add,
    Cancel,
    All,
    None,
}

pub(super) struct Picker {
    pub board: Uuid,
    pub original: Option<Selection>,
    zip: bool,
    name: String,
    input: crossbeam_channel::Sender<Vec<usize>>,
    previews: crossbeam_channel::Receiver<Preview>,
    thumbnails: HashMap<usize, egui::TextureHandle>,
    order: VecDeque<usize>,
    requested: HashSet<usize>,
    unavailable: HashSet<usize>,
    selection: BTreeSet<usize>,
    range: String,
    invalid: bool,
    failed: bool,
    anchor: Option<usize>,
    cancel: Arc<AtomicBool>,
}

impl Picker {
    pub(super) fn open(
        path: PathBuf,
        board: Uuid,
        wake: Arc<dyn Fn() + Send + Sync>,
    ) -> std::io::Result<Self> {
        let zip = path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("zip"));
        let name = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let (input, requests) = crossbeam_channel::bounded::<Vec<usize>>(1);
        let (send, previews) = crossbeam_channel::bounded(4);
        let cancel = Arc::new(AtomicBool::new(false));
        let cancelled = cancel.clone();
        std::thread::Builder::new()
            .name("import-picker".into())
            .spawn(move || {
                let send_preview = |message| {
                    let result = send.send(message);
                    wake();
                    result.is_ok()
                };
                let run = |source, render: &mut dyn FnMut(usize) -> Option<moth_io::Mip>| {
                    if !send_preview(Preview::Opened(source)) {
                        return;
                    }
                    while let Ok(indices) = requests.recv() {
                        for index in indices {
                            let preview = match render(index) {
                                Some(bitmap) => Preview::Page(index, bitmap),
                                None => Preview::Unavailable(index),
                            };
                            if !send_preview(preview) {
                                return;
                            }
                        }
                    }
                };
                if zip {
                    let Ok((mut archive, names)) = zip_images(&path) else {
                        send_preview(Preview::Failed);
                        return;
                    };
                    let names = Arc::new(names);
                    run(Selection::Zip(path, names.clone()), &mut |index| {
                        let bytes = archive.read(names.get(index)?).ok()?;
                        moth_io::decode(&bytes, 192).ok()?.mips.into_iter().next()
                    });
                } else if let Ok((original, mut document)) =
                    Original::open_cancellable(&path, Some(cancelled))
                {
                    run(Selection::Pdf(original), &mut |index| {
                        document.render(index as u32, 192).ok()
                    });
                } else {
                    send_preview(Preview::Failed);
                }
            })?;
        Ok(Self {
            board,
            original: None,
            zip,
            name,
            input,
            previews,
            thumbnails: HashMap::new(),
            order: VecDeque::new(),
            requested: HashSet::new(),
            unavailable: HashSet::new(),
            selection: BTreeSet::new(),
            range: String::new(),
            invalid: false,
            failed: false,
            anchor: None,
            cancel,
        })
    }

    pub(super) fn selected(&self) -> Vec<usize> {
        self.selection.iter().copied().collect()
    }

    pub(super) fn can_add(&self) -> bool {
        !self.invalid && !self.selection.is_empty()
    }

    pub(super) fn select_all(&mut self, all: bool) {
        let count = self.original.as_ref().map_or(0, Selection::len);
        self.selection = if all {
            (0..count).collect()
        } else {
            BTreeSet::new()
        };
        self.anchor = None;
        self.sync_range();
    }

    fn sync_range(&mut self) {
        let mut pages = self.selection.iter().map(|index| index + 1).peekable();
        let mut ranges = Vec::new();
        while let Some(first) = pages.next() {
            let mut last = first;
            while pages.peek().copied() == Some(last + 1) {
                pages.next();
                last += 1;
            }
            ranges.push(if first == last {
                first.to_string()
            } else {
                format!("{first}-{last}")
            });
        }
        self.range = ranges.join(", ");
        self.invalid = false;
    }

    pub(super) fn show(&mut self, ctx: &egui::Context) -> Option<Answer> {
        use moth_ui::{Text, text};
        for preview in self.previews.try_iter() {
            match preview {
                Preview::Opened(original) => self.original = Some(original),
                Preview::Page(index, bitmap) => {
                    self.requested.remove(&index);
                    if let std::collections::hash_map::Entry::Vacant(slot) =
                        self.thumbnails.entry(index)
                    {
                        let image = egui::ColorImage::from_rgba_unmultiplied(
                            [bitmap.width as usize, bitmap.height as usize],
                            &bitmap.bytes,
                        );
                        slot.insert(ctx.load_texture(
                            format!("Import preview {index}"),
                            image,
                            egui::TextureOptions::LINEAR,
                        ));
                        self.order.push_back(index);
                    }
                }
                Preview::Unavailable(index) => {
                    self.requested.remove(&index);
                    self.unavailable.insert(index);
                }
                Preview::Failed => self.failed = true,
            }
        }
        let mut answer = None;
        let theme = moth_ui::tokens(ctx);
        let cell = theme.space_xl as f32 * 4.0;
        let modal = moth_ui::theme::dialog(ctx, egui::Id::unique("pdf-page-picker"));
        let dialog = modal.show(ctx, |ui| {
            ui.set_width((cell * 5.0).min(ctx.content_rect().width() * 0.9));
            moth_ui::icons::dialog_title(
                ui,
                text(if self.zip {
                    Text::ImportZip
                } else {
                    Text::ImportPdf
                }),
            );
            ui.label(&self.name);
            if self.failed {
                ui.label(text(if self.zip {
                    Text::ZipOpenFailed
                } else {
                    Text::PdfOpenFailed
                }));
            } else if let Some(count) = self.original.as_ref().map(Selection::len) {
                ui.horizontal_wrapped(|ui| {
                    if ui.button(text(Text::SelectAll)).clicked() {
                        answer = Some(Answer::All);
                    }
                    if ui.button(text(Text::Deselect)).clicked() {
                        answer = Some(Answer::None);
                    }
                    ui.label(format!("{} / {count}", self.selection.len()));
                });
                if ui
                    .add(
                        egui::TextEdit::singleline(&mut self.range).hint_text(text(if self.zip {
                            Text::ZipRange
                        } else {
                            Text::PdfRange
                        })),
                    )
                    .changed()
                {
                    self.anchor = None;
                    if self.range.trim().is_empty() {
                        self.selection.clear();
                        self.invalid = false;
                    } else if let Some(parsed) = pages(&self.range, count) {
                        self.selection = parsed.into_iter().collect();
                        self.invalid = false;
                    } else {
                        self.invalid = true;
                    }
                }
                if self.invalid {
                    ui.label(text(if self.zip {
                        Text::ZipRangeInvalid
                    } else {
                        Text::PdfRangeInvalid
                    }));
                }
                let columns = ((ui.available_width() / cell) as usize).max(1);
                let mut visible = Vec::new();
                egui::ScrollArea::vertical()
                    .max_height((ctx.content_rect().height() * 0.55).min(cell * 16.0))
                    .show_rows(ui, cell, count.div_ceil(columns), |ui, rows| {
                        for row in rows {
                            ui.horizontal(|ui| {
                                for index in row * columns..((row + 1) * columns).min(count) {
                                    visible.push(index);
                                    ui.vertical(|ui| {
                                        ui.set_width(cell - theme.space_s as f32);
                                        let clicked = if let Some(texture) =
                                            self.thumbnails.get(&index)
                                        {
                                            ui.add(
                                                egui::Image::new(texture)
                                                    .max_size(egui::vec2(cell * 0.75, cell * 0.69))
                                                    .sense(egui::Sense::click()),
                                            )
                                            .clicked()
                                        } else {
                                            ui.allocate_space(egui::vec2(cell * 0.75, cell * 0.69));
                                            false
                                        };
                                        let label = ui.selectable_label(
                                            self.selection.contains(&index),
                                            (index + 1).to_string(),
                                        );
                                        if let Some(Selection::Zip(_, names)) = &self.original {
                                            label.clone().on_hover_text(&names[index]);
                                        }
                                        if label.clicked() || clicked {
                                            if ui.input(|input| input.modifiers.shift)
                                                && let Some(anchor) = self.anchor
                                            {
                                                self.selection
                                                    .extend(anchor.min(index)..=anchor.max(index));
                                            } else if !self.selection.remove(&index) {
                                                self.selection.insert(index);
                                            }
                                            self.anchor = Some(index);
                                            self.sync_range();
                                        }
                                    });
                                }
                            });
                        }
                    });
                for oldest in evict_previews(&mut self.order, &visible) {
                    self.thumbnails.remove(&oldest);
                }
                let missing = visible
                    .into_iter()
                    .filter(|index| {
                        !self.thumbnails.contains_key(index)
                            && !self.requested.contains(index)
                            && !self.unavailable.contains(index)
                    })
                    .take(24)
                    .collect::<Vec<_>>();
                if !missing.is_empty() && self.input.try_send(missing.clone()).is_ok() {
                    self.requested.extend(missing);
                }
            } else {
                ui.spinner();
            }
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        self.can_add(),
                        egui::Button::new(text(if self.zip {
                            Text::ZipAddImages
                        } else {
                            Text::PdfAddPages
                        })),
                    )
                    .clicked()
                {
                    answer = Some(Answer::Add);
                }
                if ui.button(text(Text::Cancel)).clicked() {
                    answer = Some(Answer::Cancel);
                }
            });
        });
        answer.or_else(|| dialog.should_close().then_some(Answer::Cancel))
    }
}

fn evict_previews<'a>(
    order: &'a mut VecDeque<usize>,
    visible: &[usize],
) -> impl Iterator<Item = usize> + 'a {
    for index in visible {
        if let Some(position) = order.iter().position(|key| key == index) {
            order.remove(position);
            order.push_back(*index);
        }
    }
    order.drain(..order.len().saturating_sub(96))
}

impl Drop for Picker {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

pub(super) struct Original {
    path: PathBuf,
    hash: BlobId,
    pub pages: Vec<[f32; 2]>,
}

impl Original {
    pub(super) fn open(path: &Path) -> anyhow::Result<(Self, Pdf)> {
        Self::open_cancellable(path, None)
    }

    fn open_cancellable(
        path: &Path,
        cancel: Option<Arc<AtomicBool>>,
    ) -> anyhow::Result<(Self, Pdf)> {
        let path = std::path::absolute(path)?;
        let (pdf, hash) = moth_platform::pdf::open_file(&path, cancel)?;
        let original = Self {
            path,
            hash,
            pages: pdf.pages().to_vec(),
        };
        Ok((original, pdf))
    }

    pub(super) fn batch(
        &self,
        storage: &DesktopStorage,
        scene: &Scene,
        pages: &[usize],
        at: [f32; 2],
    ) -> anyhow::Result<Vec<(Command, Option<moth_format::Handle>)>> {
        let mut z = scene.items().map(|item| &item.z).max().cloned();
        let mut items = Vec::with_capacity(pages.len());
        let name = self.path.file_name().unwrap_or_default().to_string_lossy();
        for &index in pages {
            let [width, height] = *self
                .pages
                .get(index)
                .ok_or_else(|| anyhow::anyhow!("PDF page is out of range"))?;
            let mut item = Item::pdf_page(
                self.hash,
                index as u32,
                Rect {
                    x: at[0],
                    y: at[1],
                    width,
                    height,
                },
                z.as_ref(),
            );
            item.name = format!("{name} · {}", index + 1);
            z = Some(item.z.clone());
            items.push(item);
        }
        let refs: Vec<_> = items.iter().collect();
        let layout = arrange::counted(
            &refs,
            arrange::Arrange::Vertical,
            (pages.len().max(1) as f64).sqrt().ceil() as usize,
            24.,
        );
        let positions: std::collections::HashMap<_, _> = layout
            .into_iter()
            .filter_map(|command| match command {
                Command::SetRect { id, rect } => Some((id, rect)),
                _ => None,
            })
            .collect();
        let handle = storage.register(self.path.clone())?;
        let source = storage.source_of(handle);
        Ok(items
            .into_iter()
            .map(|mut item| {
                if let Some(&rect) = positions.get(&item.id) {
                    item.rect = rect;
                }
                item.source = source.clone();
                (Command::Insert(item), Some(handle))
            })
            .collect())
    }
}

pub(super) fn pages(range: &str, count: usize) -> Option<Vec<usize>> {
    if range.trim() == "*" {
        return Some((0..count).collect());
    }
    let mut selected = std::collections::BTreeSet::new();
    for part in range.split(',') {
        let parse = |value: &str| {
            value
                .trim()
                .parse::<usize>()
                .ok()
                .filter(|n| (1..=count).contains(n))
        };
        let (first, last) = match part.trim().split_once(['-', '–', '—']) {
            Some((first, last)) => (parse(first)?, parse(last)?),
            None => {
                let page = parse(part)?;
                (page, page)
            }
        };
        if first > last {
            return None;
        }
        selected.extend(first - 1..last);
    }
    Some(selected.into_iter().collect())
}

#[cfg(test)]
mod tests {
    #[test]
    fn scrolling_past_the_preview_budget_keeps_visible_images() {
        let mut order = (0..100).collect();
        let removed: Vec<_> = super::evict_previews(&mut order, &[0, 98, 99]).collect();
        assert_eq!(removed, [1, 2, 3, 4]);
        assert_eq!(order.len(), 96);
    }

    #[test]
    fn pdf_range_is_one_based_sorted_unique_and_bounded() {
        assert_eq!(super::pages(" 4, 1-3, 2 ", 4), Some(vec![0, 1, 2, 3]));
        assert_eq!(super::pages("*", 3), Some(vec![0, 1, 2]));
        for invalid in ["0", "7", "4-2", "2,", "1--2"] {
            assert_eq!(super::pages(invalid, 4), None);
        }
    }
}
