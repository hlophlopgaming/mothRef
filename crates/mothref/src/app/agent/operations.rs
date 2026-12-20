// SPDX-License-Identifier: GPL-3.0-or-later
//! Agent operations reuse the GUI geometry helpers and the durable storage worker.
use super::*;
use crate::app::{arrange, groups};
use moth_scene::{FractionalIndex, ImageMark, Sampling, Uuid};
use std::collections::HashSet;

fn all_entries() -> String {
    "*".to_owned()
}

#[derive(Clone, Debug, Deserialize, clap::Subcommand)]
#[serde(tag = "op", rename_all = "kebab-case", deny_unknown_fields)]
pub(super) enum Operation {
    #[command(about = "List operations, GUI coverage and the embedded agent guide")]
    Commands,
    #[command(about = "Inspect native protocol and current registered GUI actions.")]
    Capabilities,
    #[command(about = "Capture a native PNG preview bundle with pixel/board transforms")]
    Preview {
        path: PathBuf,
        #[arg(long, default_value_t = 1024)]
        #[serde(default = "preview_side")]
        side: u32,
    },
    #[command(about = "Inspect the latest completed preview without rendering")]
    PreviewLatest { path: PathBuf },
    #[command(about = "Sample a native bounded image preview, without using the clipboard.")]
    Sample {
        #[arg(long, allow_hyphen_values = true)]
        id: String,
        #[arg(long, value_parser = super::cli::pair, allow_hyphen_values = true)]
        point: [f32; 2],
    },
    #[command(about = "Create a new native board; existing files are refused.")]
    Create { path: PathBuf },
    #[command(about = "Open a moth/bee/pur board in this session.")]
    Open { path: PathBuf },
    #[command(about = "Checkpoint through the native storage worker.")]
    Save { path: Option<PathBuf> },
    #[command(
        about = "Inspect z-sorted items, frame/rotated bounds and centers, global board bounds, coordinate conventions, blobs and recovery state."
    )]
    Info {
        #[serde(default)]
        #[arg(long, default_value_t = 0)]
        offset: usize,
        #[serde(default = "page_size")]
        #[arg(long, default_value_t = 1000)]
        limit: usize,
    },
    #[command(about = "Find board items by text, tag and image mark")]
    Find {
        #[serde(default)]
        #[arg(long, default_value = "")]
        query: String,
        #[serde(default)]
        #[arg(long, default_value = "")]
        tag: String,
        #[arg(long)]
        mark: Option<String>,
        #[serde(default)]
        #[arg(long, default_value_t = 0)]
        offset: usize,
    },
    #[command(about = "Replace local tags on an image in a saved board")]
    Tag {
        #[arg(long)]
        id: String,
        #[arg(long)]
        tags: String,
    },
    #[command(about = "Validate the board through the native reader; recovered tails fail.")]
    Check,
    #[command(about = "Add a local image or explicitly download an HTTP(S) image.")]
    Add {
        #[serde(default)]
        #[arg(long)]
        group_origin: bool,
        #[arg(required_unless_present = "url", conflicts_with = "url")]
        path: Option<PathBuf>,
        #[arg(long)]
        url: Option<String>,
        #[arg(long, value_parser = super::cli::pair, allow_hyphen_values = true)]
        at: Option<[f32; 2]>,
    },
    #[command(about = "Add images from a ZIP in path order, optionally by one-based range.")]
    ImportZip {
        path: PathBuf,
        #[arg(long, default_value = "*")]
        #[serde(default = "all_entries")]
        images: String,
    },
    #[command(about = "Add selected PDF pages as separate references, keeping the original PDF.")]
    ImportPdf {
        path: PathBuf,
        #[arg(long, default_value = "*")]
        #[serde(default = "all_entries")]
        pages: String,
    },
    #[command(about = "Add a formatted text note sized to its content.")]
    Note {
        text: String,
        /// Anchor to an image or add directly to a group.
        #[arg(long)]
        parent: Option<String>,
        #[arg(long, value_parser = ["note", "label", "list", "heading"])]
        kind: Option<String>,
        #[arg(long, value_parser = super::cli::pair, allow_hyphen_values = true)]
        at: Option<[f32; 2]>,
        #[arg(long)]
        note_color: Option<u8>,
    },
    #[command(about = "Draw a vector stroke or connect two canvas items with an arrow.")]
    Stroke {
        #[arg(long, default_value = "pen", value_parser = ["pen", "marker", "arrow", "line", "rectangle", "ellipse"])]
        #[serde(default = "pen_style")]
        style: String,
        /// Add a pen or marker stroke to the board's shared drawing layer.
        #[arg(long)]
        #[serde(default)]
        drawing_layer: bool,
        #[arg(long = "point", required_unless_present = "from", value_parser = super::cli::pair, allow_hyphen_values = true)]
        #[serde(default)]
        points: Vec<[f32; 2]>,
        #[arg(long, requires = "to", conflicts_with = "points")]
        from: Option<String>,
        #[arg(long, requires = "from", conflicts_with = "points")]
        to: Option<String>,
        #[arg(long)]
        width: Option<f32>,
        #[arg(long, value_parser = super::cli::color)]
        color: Option<u32>,
    },
    #[command(about = "Edit a frame, note, label or content transform.")]
    Edit {
        #[arg(long, allow_hyphen_values = true)]
        id: String,
        #[arg(long, value_parser = super::cli::rectangle, allow_hyphen_values = true)]
        rect: Option<[f32; 4]>,
        #[arg(long, allow_hyphen_values = true)]
        text: Option<String>,
        #[arg(long, allow_hyphen_values = true)]
        name: Option<String>,
        #[command(flatten)]
        transform: Option<Patch>,
    },
    #[command(about = "Arrange images and notes with the GUI layout algorithms.")]
    #[command(name = "arrange", alias = "layout")]
    Layout {
        #[arg(long, default_value = "grid", value_parser = ["horizontal", "vertical", "grid", "optimal"])]
        mode: String,
        #[serde(default)]
        #[arg(long = "id", value_delimiter = ',', num_args = 1..)]
        ids: Vec<String>,
        #[serde(default)]
        #[arg(long, default_value_t = 0.0)]
        gap: f32,
        #[arg(long, allow_hyphen_values = true)]
        order: Option<String>,
        #[arg(long, allow_hyphen_values = true)]
        count: Option<usize>,
    },
    #[command(about = "Align visible envelopes, distribute or stack.")]
    Align {
        #[arg(long, value_parser = ["left", "right", "top", "bottom", "horizontal", "vertical", "stack"])]
        mode: String,
        #[serde(default)]
        #[arg(long = "id", value_delimiter = ',', num_args = 1..)]
        ids: Vec<String>,
    },
    #[command(about = "Match the first z-sorted item, preserving aspect except size.")]
    Normalize {
        #[arg(long, value_parser = ["width", "height", "size", "area"])]
        mode: String,
        #[serde(default)]
        #[arg(long = "id", value_delimiter = ',', num_args = 1..)]
        ids: Vec<String>,
    },
    #[command(about = "Scale size and positions about the first item.")]
    Scale {
        #[arg(long, allow_hyphen_values = true)]
        factor: f32,
        #[serde(default)]
        #[arg(long = "id", value_delimiter = ',', num_args = 1..)]
        ids: Vec<String>,
    },
    #[command(about = "Move frames, including members of selected groups.")]
    Move {
        #[arg(long = "by", alias = "delta", value_parser = super::cli::pair, allow_hyphen_values = true)]
        delta: [f32; 2],
        #[serde(default)]
        #[arg(long = "id", value_delimiter = ',', num_args = 1..)]
        ids: Vec<String>,
    },
    #[command(about = "Move items together to an edge of an explicit board-space frame.")]
    MoveToFrameEdge {
        #[arg(long, value_enum)]
        edge: arrange::FrameEdge,
        #[arg(long, value_parser = super::cli::rectangle, allow_hyphen_values = true)]
        frame: [f32; 4],
        #[serde(default)]
        #[arg(long = "id", value_delimiter = ',', num_args = 1..)]
        ids: Vec<String>,
    },
    #[command(about = "Copy items and remap copied group memberships.")]
    Duplicate {
        #[arg(long = "by", alias = "delta", value_parser = super::cli::pair, allow_hyphen_values = true)]
        delta: Option<[f32; 2]>,
        #[serde(default)]
        #[arg(long = "id", value_delimiter = ',', num_args = 1..)]
        ids: Vec<String>,
    },
    #[command(about = "Delete explicitly selected subtrees, children first.")]
    Delete {
        #[arg(long = "id", value_delimiter = ',', num_args = 1.., required = true)]
        ids: Vec<String>,
    },
    #[command(about = "Group loose images by their stored origin; existing groups are preserved.")]
    GroupOrigin {
        #[serde(default)]
        #[arg(long = "id", value_delimiter = ',', num_args = 1..)]
        ids: Vec<String>,
    },
    #[command(
        about = "Snap the first selected displayed bounds to grid points on both axes, moving the selection together."
    )]
    SnapGrid {
        #[serde(default = "grid_spacing")]
        #[arg(long, default_value_t = 100.)]
        step: f32,
        #[serde(default)]
        #[arg(long = "id", value_delimiter = ',', num_args = 1..)]
        ids: Vec<String>,
    },
    #[command(about = "Group explicitly selected items.")]
    Group {
        #[arg(long = "id", value_delimiter = ',', num_args = 1.., required = true)]
        ids: Vec<String>,
        #[serde(default)]
        #[arg(long, default_value = "")]
        title: String,
        #[serde(default)]
        #[arg(long, default_value_t = 0, value_parser = super::cli::color)]
        color: u32,
    },
    #[command(about = "Dissolve selected top-level groups and preserve members.")]
    Ungroup {
        #[arg(long = "id", value_delimiter = ',', num_args = 1.., required = true)]
        ids: Vec<String>,
    },
    #[command(about = "Rename/recolor a group.")]
    GroupEdit {
        #[arg(long, allow_hyphen_values = true)]
        id: String,
        #[arg(long)]
        title: String,
        #[arg(long, value_parser = super::cli::color)]
        color: u32,
    },
    #[command(about = "Reparent an item; cycles and excessive nesting are refused.")]
    Parent {
        #[arg(long, allow_hyphen_values = true)]
        id: String,
        #[arg(long, allow_hyphen_values = true)]
        parent: Option<String>,
    },
    #[command(about = "Change image/note z-order; group backdrop order is derived.")]
    Order {
        #[arg(long, value_parser = ["raise", "lower", "top", "bottom"])]
        mode: String,
        #[arg(long = "id", value_delimiter = ',', num_args = 1.., required = true)]
        ids: Vec<String>,
    },
    #[command(about = "Reset original-backed geometry or match original pixel scale.")]
    Reset {
        #[arg(long, value_parser = ["scale", "normalize", "crop", "all"])]
        mode: String,
        #[arg(long = "id", value_delimiter = ',', num_args = 1..)]
        ids: Vec<String>,
    },
    #[command(about = "Undo within a JSON-lines session or batch; history ends with the process.")]
    Undo,
    #[command(about = "Redo within a JSON-lines session or batch; history ends with the process.")]
    Redo,
    #[command(about = "Inspect GIF animation frame count and delays.")]
    GifInfo {
        #[arg(long)]
        id: String,
    },
    #[command(
        about = "Export a composited GIF frame to PNG, or add it to the board when no PNG path is supplied."
    )]
    GifFrame {
        #[arg(long)]
        id: String,
        #[arg(long)]
        frame: usize,
        path: Option<PathBuf>,
        #[arg(long, value_parser = super::cli::pair, allow_hyphen_values = true, conflicts_with = "path")]
        at: Option<[f32; 2]>,
    },
    #[command(about = "Export using the real native renderer. Pass --overwrite to replace a file.")]
    Export {
        #[arg(long, default_value = "scene")]
        kind: String,
        path: PathBuf,
        #[serde(default)]
        #[arg(long = "id", value_delimiter = ',', num_args = 1..)]
        ids: Vec<String>,
        #[serde(default = "export_side")]
        #[arg(long, default_value_t = 2048)]
        side: u32,
        #[arg(long, value_parser = super::cli::rectangle, allow_hyphen_values = true)]
        region: Option<[f32; 4]>,
        #[serde(default)]
        #[arg(long)]
        with_overlays: bool,
        #[serde(default)]
        #[arg(long)]
        overwrite: bool,
        /// File format for separate edited images.
        #[arg(long, value_parser = ["png", "jpg", "jpeg"])]
        image_format: Option<String>,
    },
    #[command(
        about = "Measure an image's colors and put a color gamut card beside it, with an arrow to the image; given a gamut card, measure its image again."
    )]
    Gamut {
        #[arg(long, allow_hyphen_values = true)]
        id: String,
        /// windows (gamut windows), cells (painter's cells) or shares (hue shares and marked main colors).
        #[serde(default)]
        #[arg(long)]
        view: Option<String>,
        /// Order of the main colors: share, warm, light, hue or saturation.
        #[serde(default)]
        #[arg(long)]
        sort: Option<String>,
        #[serde(default)]
        #[arg(long, value_parser = super::cli::pair, allow_hyphen_values = true)]
        at: Option<[f32; 2]>,
    },
    #[command(about = "Read original pixel coordinates and image metadata.")]
    PixelInfo {
        #[arg(long, allow_hyphen_values = true)]
        id: String,
        #[arg(long, value_parser = super::cli::pair, allow_hyphen_values = true)]
        point: [f32; 2],
    },
}
fn pen_style() -> String {
    "pen".into()
}
fn grid_spacing() -> f32 {
    100.
}
fn preview_side() -> u32 {
    1024
}
fn page_size() -> usize {
    1000
}
fn export_side() -> u32 {
    2048
}
#[derive(Clone, Debug, Deserialize, clap::Args)]
#[serde(deny_unknown_fields)]
pub(super) struct Patch {
    #[arg(long, allow_hyphen_values = true)]
    rotation: Option<f32>,
    #[arg(long, allow_hyphen_values = true)]
    opacity: Option<f32>,
    #[arg(long, action = clap::ArgAction::Set, num_args = 0..=1, default_missing_value = "true")]
    grayscale: Option<bool>,
    #[arg(
        long,
        allow_hyphen_values = true,
        help = "Image smoothing for stills and GIF playback (0=canvas, 1=smooth, 2=nearest, 3=automatic)."
    )]
    sampling: Option<u8>,
    #[arg(long, allow_hyphen_values = true)]
    note_font_size: Option<f32>,
    #[arg(long, action = clap::ArgAction::Set, num_args = 0..=1, default_missing_value = "true")]
    note_wrap: Option<bool>,
    #[arg(long, action = clap::ArgAction::Set, num_args = 0..=1, default_missing_value = "true")]
    note_markup: Option<bool>,
    #[arg(long)]
    note_color: Option<u8>,
    #[arg(long, value_parser = ["none", "star", "diamond", "yellow", "blue", "green"])]
    image_mark: Option<String>,
    /// Comma-separated guide presets, off, toggle or cycle.
    #[arg(long)]
    overlay: Option<String>,
    /// Rectangular grid columns.
    #[arg(long, value_parser = clap::value_parser!(u8).range(1..=64))]
    overlay_columns: Option<u8>,
    #[arg(long, value_parser = clap::value_parser!(u8).range(1..=64))]
    overlay_rows: Option<u8>,
    /// Square cells along the short side.
    #[arg(long, value_parser = clap::value_parser!(u8).range(1..=64))]
    overlay_square_count: Option<u8>,
    /// Clockwise quarter turns for the golden spiral.
    #[arg(long, value_parser = clap::value_parser!(u8).range(0..=3))]
    overlay_turn: Option<u8>,
    #[arg(long, action = clap::ArgAction::Set, num_args = 0..=1, default_missing_value = "true")]
    overlay_mirror: Option<bool>,
    #[arg(long, action = clap::ArgAction::Set, num_args = 0..=1, default_missing_value = "true")]
    overlay_inscribed: Option<bool>,
    #[arg(long)]
    overlay_ratio: Option<f32>,
    #[arg(long, value_parser = super::cli::color)]
    overlay_color: Option<u32>,
    #[arg(long, value_parser = clap::value_parser!(u8).range(0..=100))]
    overlay_opacity: Option<u8>,
    #[arg(long, value_parser = super::cli::flip)]
    flip: Option<[bool; 2]>,
    #[arg(long, value_parser = super::cli::pair, allow_hyphen_values = true)]
    content_offset: Option<[f32; 2]>,
    #[arg(long, allow_hyphen_values = true)]
    content_scale: Option<f32>,
    #[arg(long, allow_hyphen_values = true)]
    content_rotation: Option<f32>,
}
fn id(value: &str) -> Result<Uuid> {
    Uuid::parse_str(value).context("expected item UUID")
}
impl Operation {
    pub(super) fn mutates(&self) -> bool {
        use Operation::*;
        match self {
            Commands
            | Capabilities
            | Preview { .. }
            | PreviewLatest { .. }
            | Sample { .. }
            | Open { .. }
            | Find { .. }
            | Info { .. }
            | Check
            | Export { .. }
            | GifInfo { .. }
            | PixelInfo { .. } => false,
            GifFrame { path, .. } => path.is_none(),
            Create { .. }
            | Tag { .. }
            | Save { .. }
            | Add { .. }
            | ImportZip { .. }
            | ImportPdf { .. }
            | Gamut { .. }
            | Note { .. }
            | Stroke { .. }
            | Edit { .. }
            | Layout { .. }
            | Align { .. }
            | Normalize { .. }
            | Scale { .. }
            | Move { .. }
            | MoveToFrameEdge { .. }
            | Duplicate { .. }
            | Delete { .. }
            | SnapGrid { .. }
            | GroupOrigin { .. }
            | Group { .. }
            | Ungroup { .. }
            | GroupEdit { .. }
            | Parent { .. }
            | Order { .. }
            | Reset { .. }
            | Undo
            | Redo => true,
        }
    }
}
impl Session {
    fn selected(&self, ids: &[String], members: bool) -> Result<Vec<&Item>> {
        let mut selected: HashSet<_> = ids.iter().map(|v| id(v)).collect::<Result<_>>()?;
        for id in &selected {
            ensure!(self.scene.get(*id).is_some(), "item {id} does not exist");
        }
        if ids.is_empty() {
            selected.extend(self.scene.items().map(|i| i.id));
        }
        if members {
            for group in selected.clone() {
                selected.extend(self.scene.descendants(group));
            }
        }
        let mut items: Vec<_> = selected
            .into_iter()
            .filter_map(|id| self.scene.get(id))
            .collect();
        items.sort_by(|a, b| a.z.cmp(&b.z).then(a.id.cmp(&b.id)));
        Ok(items)
    }
    pub(super) fn execute(&mut self, op: Operation, dry_run: bool) -> Result<Value> {
        use Operation::*;
        match op {
            Commands => Ok(
                json!({"protocol":1,"operations":serde_json::from_str::<Value>(include_str!("api.json"))?,"gui_actions":serde_json::from_str::<Value>(include_str!("actions.json"))?,"command_names":super::cli::command_names(),"agent_guide":include_str!("../../../../../skills/cli-anything-mothref/SKILL.md")}),
            ),
            Preview { path, side } => super::preview::capture(self, path, side, dry_run),
            PreviewLatest { path } => super::preview::latest(path),
            Capabilities => Ok(
                json!({"protocol":1,"gui_actions":crate::app::bindings::ACTIONS.iter().map(|a|a.id()).collect::<Vec<_>>()}),
            ),
            Gamut {
                id: identity,
                view,
                sort,
                at,
            } => {
                let target = id(&identity)?;
                let item = self
                    .scene
                    .get(target)
                    .context("item does not exist")?
                    .clone();
                let view = view
                    .map(|view| {
                        ["windows", "cells", "shares"]
                            .iter()
                            .position(|v| *v == view)
                            .context("view must be windows, cells or shares")
                    })
                    .transpose()?;
                let sort = sort
                    .map(|sort| {
                        ["share", "warm", "light", "hue", "saturation"]
                            .iter()
                            .position(|v| *v == sort)
                            .context("sort must be share, warm, light, hue or saturation")
                    })
                    .transpose()?;
                // A card: measure its image again, keeping place, view and order.
                if let Some(old) = item.gamut() {
                    let old = old.clone();
                    let image = old.image.context("this gamut card has no image")?;
                    ensure!(
                        self.scene.get(image).is_some(),
                        "the card's image is no longer on the board"
                    );
                    let mut gamut = self.measure_gamut(image)?;
                    gamut.view = view.map_or(old.view, |v| v as u8);
                    gamut.sort = sort.map_or(old.sort, |v| v as u8);
                    let mut updated = item.clone();
                    updated.content = moth_scene::Content::Gamut(Box::new(gamut));
                    let geometry = item_json(&updated);
                    self.apply(vec![Command::Remove(target), Command::Insert(updated)])?;
                    return Ok(json!({"id":identity,"item":geometry}));
                }
                ensure!(
                    item.blob().is_some(),
                    "gamut needs an image or a gamut card id"
                );
                let image = target;
                let bounds = moth_scene::footprint(&item);
                let mut gamut = self.measure_gamut(image)?;
                gamut.view = view.unwrap_or(0) as u8;
                gamut.sort = sort.unwrap_or(0) as u8;
                let width = (bounds.width.max(bounds.height) * 0.6).clamp(240., 4000.);
                let at = at.unwrap_or([bounds.x + bounds.width + width * 0.25, bounds.y]);
                let card = Item::gamut_card(
                    gamut,
                    rect([at[0], at[1], width, width * 1.3])?,
                    self.top().as_ref(),
                );
                let identity = card.id.to_string();
                let geometry = item_json(&card);
                self.apply(vec![Command::Insert(card)])?;
                Ok(json!({"id":identity,"item":geometry}))
            }
            Sample {
                id: identity,
                point,
            } => self.request(Request::Export(
                moth_platform::export::Target::InspectSample {
                    id: id(&identity)?,
                    point,
                },
            )),
            Create { path } => {
                ensure!(
                    self.path.is_none() && self.scene.is_empty(),
                    "session already has a board"
                );
                ensure!(!path.exists(), "destination already exists");
                ensure!(
                    path.extension()
                        .is_some_and(|e| e.eq_ignore_ascii_case("moth")),
                    "use a .moth destination"
                );
                self.path = Some(path);
                Ok(self.info(0, 1000))
            }
            Open { path } => {
                ensure!(
                    self.path.is_none() && self.scene.is_empty(),
                    "session already has a board"
                );
                let extension = path
                    .extension()
                    .and_then(|v| v.to_str())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                let request = match extension.as_str() {
                    "moth" => Request::Open(path.clone()),
                    "bee" => Request::ImportBee(path.clone()),
                    "pur" => Request::ImportPur(path.clone()),
                    _ => bail!("supported boards: .moth, .bee, .pur"),
                };
                let result = self.request(request)?;
                if extension == "moth" {
                    self.path = Some(path);
                }
                Ok(json!({"import":result,"board":self.info(0,1000)}))
            }
            Save { path } => {
                let path = path
                    .or_else(|| self.path.clone())
                    .context("save needs a .moth path")?;
                if dry_run {
                    return Ok(json!({"would_save":path}));
                }
                let fresh = !path.try_exists()?;
                let result = self.request(Request::Save(path.clone()))?;
                if fresh {
                    self.recovered = false;
                }
                self.path = Some(path);
                Ok(result)
            }
            Info { offset, limit } => Ok(self.info(offset, limit)),
            Find {
                query,
                tag,
                mark,
                offset,
            } => {
                let data = match &self.path {
                    Some(path) if path.try_exists()? => {
                        moth_platform::library::references::References::load(&self.storage, path)?
                    }
                    _ => Default::default(),
                };
                let mark = mark
                    .map(|name| {
                        ImageMark::ALL
                            .into_iter()
                            .find(|m| m.name() == name)
                            .context("unknown image mark")
                    })
                    .transpose()?;
                let q = query.trim().to_lowercase();
                let tag = tag.trim().to_lowercase();
                let mut hits: Vec<_> = self
                    .scene
                    .items()
                    .filter(|item| crate::app::references::matches(item, &data, &q, &tag, mark))
                    .collect();
                hits.sort_by_key(|i| i.id);
                Ok(
                    json!({"total":hits.len(),"items":hits.into_iter().skip(offset).take(1000).map(|i|json!({"id":i.id.to_string(),"name":i.name,"tags":data.tags.get(&i.id.to_string()),"bounds":rect_json(moth_scene::footprint(i))})).collect::<Vec<_>>()}),
                )
            }
            Tag { id: identity, tags } => {
                let path = self
                    .path
                    .as_ref()
                    .context("save the board before tagging")?;
                let item = self
                    .scene
                    .get(id(&identity)?)
                    .context("item does not exist")?;
                ensure!(item.blob().is_some(), "select an image");
                let mut data =
                    moth_platform::library::references::References::load(&self.storage, path)?;
                let tags = crate::app::references::clean_tags(&tags);
                ensure!(tags.len() <= 1024, "tags exceed 1024 bytes");
                let key = item.id.to_string();
                if tags.is_empty() {
                    data.tags.remove(&key);
                } else {
                    data.tags.insert(key.clone(), tags.clone());
                }
                if !dry_run {
                    data.save(&self.storage, path)?;
                }
                Ok(json!({"id":key,"tags":tags}))
            }
            Check => {
                // Opening verifies chunks and original hashes through the native storage path.
                ensure!(
                    !self.recovered,
                    "board has a torn/corrupt tail; opened with recovery"
                );
                Ok(json!({"valid":true,"board":self.info(0,0)}))
            }
            Add {
                path,
                url,
                at,
                group_origin,
            } => {
                let at = at.unwrap_or_else(|| self.next_anchor());
                let (hash, size, handle, name) = match (path, url) {
                    (Some(path), None) => {
                        let path = std::path::absolute(path)?;
                        let mut bytes = Vec::new();
                        std::fs::File::open(&path)?
                            .take(moth_io::MAX_INPUT_BYTES + 1)
                            .read_to_end(&mut bytes)?;
                        ensure!(
                            bytes.len() as u64 <= moth_io::MAX_INPUT_BYTES,
                            "image exceeds record budget"
                        );
                        let size = moth_io::tiles::dimensions(&bytes)?;
                        let hash = moth_io::content_hash(&bytes);
                        let name = path
                            .file_name()
                            .context("image filename missing")?
                            .to_string_lossy()
                            .into_owned();
                        (hash, size, self.storage.register(path)?, name)
                    }
                    (None, Some(url)) => {
                        let (handle, decoded) = self.storage.import_url(&url)?;
                        (
                            decoded.hash,
                            decoded.original,
                            handle,
                            "downloaded-reference".to_owned(),
                        )
                    }
                    _ => bail!("add requires exactly one local path or URL"),
                };
                let mut item = Item::image(
                    hash,
                    rect([at[0], at[1], size[0] as f32, size[1] as f32])?,
                    self.top().as_ref(),
                );
                item.name = name;
                item.source = self.storage.source_of(handle);
                let identity = item.id;
                if group_origin {
                    let commands = groups::group_added(&self.scene, &item);
                    let mut batch = vec![(Command::Insert(item), Some(handle))];
                    batch.extend(commands.into_iter().map(|command| (command, None)));
                    self.request(Request::ApplyBatch(batch))?;
                } else {
                    self.request(Request::apply(Command::Insert(item), Some(handle)))?;
                }
                Ok(
                    json!({"id":identity.to_string(),"item":self.scene.get(identity).map(item_json)}),
                )
            }
            ImportZip { path, images } => {
                let path = std::path::absolute(path)?;
                let (mut archive, names) = crate::app::pdf::zip_images(&path)?;
                let selected = crate::app::pdf::pages(&images, names.len())
                    .context("invalid ZIP image range")?;
                let [mut x, y] = self.next_anchor();
                let mut z = self.top();
                let mut batch = Vec::with_capacity(selected.len());
                for index in selected {
                    let name = &names[index];
                    let bytes = archive.read(name)?;
                    let [width, height] = moth_io::tiles::dimensions(&bytes)?;
                    let mut item = Item::image(
                        moth_io::content_hash(&bytes),
                        rect([x, y, width as f32, height as f32])?,
                        z.as_ref(),
                    );
                    let handle = self.storage.register_zip(path.clone(), name.clone())?;
                    item.name = self.storage.source_name(handle);
                    item.source = self.storage.source_of(handle);
                    x += item.rect.width + PLACEMENT_GAP;
                    z = Some(item.z.clone());
                    batch.push((Command::Insert(item), Some(handle)));
                }
                let count = batch.len();
                self.request(Request::ApplyBatch(batch))?;
                Ok(json!({"imported_images": count}))
            }
            ImportPdf { path, pages } => {
                let (original, _) = crate::app::pdf::Original::open(&path)?;
                let selected = crate::app::pdf::pages(&pages, original.pages.len())
                    .context("invalid PDF page range")?;
                let batch =
                    original.batch(&self.storage, &self.scene, &selected, self.next_anchor())?;
                let count = batch.len();
                self.request(Request::ApplyBatch(batch))?;
                Ok(json!({"imported_pages": count}))
            }
            Note {
                mut text,
                parent,
                at,
                kind,
                note_color,
            } => {
                use moth_scene::{NoteKind, NoteLine};
                let heading = kind.as_deref() == Some("heading");
                let kind = if heading {
                    NoteKind::Label
                } else {
                    NoteKind::from_code(kind.as_deref().unwrap_or("note"))
                        .context("kind must be note, label, heading or list")?
                };
                let note_color = note_color.unwrap_or(0);
                ensure!(
                    note_color < moth_scene::NOTE_COLORS,
                    "note-color must be 0..{}",
                    moth_scene::NOTE_COLORS
                );
                if kind == NoteKind::List {
                    text = text
                        .split('\n')
                        .map(|line| {
                            if !line.trim().is_empty() && NoteLine::parse(line).1 == NoteLine::Plain
                            {
                                format!("- {line}")
                            } else {
                                line.to_owned()
                            }
                        })
                        .collect::<Vec<_>>()
                        .join("\n");
                }
                let markup = kind != NoteKind::Label;
                let at = at.unwrap_or_else(|| self.next_anchor());
                ensure!(
                    text.len() <= moth_scene::MAX_NOTE_BYTES,
                    "note exceeds the text limit"
                );
                let font_size =
                    moth_scene::NOTE_FONT_SIZE * if heading { NoteLine::Title.scale() } else { 1. };
                let wrap = kind == NoteKind::Card;
                let width = wrap.then_some(font_size * moth_ui::theme::NOTE_WIDTH_EM);
                let size = self.measure_note(&text, font_size, width, markup, kind);
                let mut item = Item::text(
                    text,
                    rect([at[0], at[1], size[0], size[1]])?,
                    self.top().as_ref(),
                );
                item.transform.note_font_size = font_size;
                item.transform.note_wrap = wrap;
                item.transform.note_markup = markup;
                item.transform.note_kind = kind;
                item.transform.note_color = note_color;
                let identity = item.id.to_string();
                let parent = parent.as_deref().map(id).transpose()?;
                if let Some(parent) = parent {
                    ensure!(
                        self.scene
                            .get(parent)
                            .is_some_and(|i| i.is_group() || i.blob().is_some()),
                        "note parent must be an image or group"
                    );
                }
                let commands = groups::insert_note(&self.scene, item, parent)
                    .context("note exceeds hierarchy depth")?;
                let Some(Command::Insert(note)) = commands.last() else {
                    unreachable!("note insertion ends with its item")
                };
                let geometry = item_json(note);
                self.apply(commands)?;
                Ok(json!({"id":identity,"item":geometry}))
            }
            Stroke {
                style,
                drawing_layer,
                points,
                from,
                to,
                width,
                color,
            } => {
                use moth_scene::StrokeStyle;
                let style = match style.as_str() {
                    "pen" => StrokeStyle::Pen,
                    "marker" => StrokeStyle::Marker,
                    "line" => StrokeStyle::Line,
                    "rectangle" => StrokeStyle::Rectangle,
                    "ellipse" => StrokeStyle::Ellipse,
                    "arrow" => StrokeStyle::Arrow,
                    _ => bail!("style must be pen, marker, arrow, line, rectangle or ellipse"),
                };
                let color = match color {
                    Some(color) => {
                        ensure!(color <= 0xff_ffff, "color must be RGB (0xRRGGBB)");
                        let [_, r, g, b] = color.to_be_bytes();
                        [r, g, b]
                    }
                    None => moth_ui::theme::annotation_color(style == StrokeStyle::Marker),
                };
                let width = width.unwrap_or_else(|| style.width());
                let top = self.top();
                ensure!(
                    !drawing_layer || style.freehand(),
                    "drawing_layer requires pen or marker"
                );
                let mut item = match (from, to) {
                    (Some(from), Some(to)) => {
                        ensure!(
                            style == StrokeStyle::Arrow && points.is_empty(),
                            "connected arrows require style arrow and two item IDs"
                        );
                        let from = self
                            .scene
                            .get(Uuid::parse_str(&from)?)
                            .context("unknown source item")?;
                        let to = self
                            .scene
                            .get(Uuid::parse_str(&to)?)
                            .context("unknown destination item")?;
                        moth_scene::Stroke::connector(from, to, width, color, top.as_ref())
                            .context("invalid connector endpoints or width")?
                    }
                    (None, None) => {
                        ensure!(
                            style.freehand() || points.len() == 2,
                            "lines, arrows, rectangles and ellipses need exactly two points"
                        );
                        moth_scene::Stroke::item(points, style, width, color, top.as_ref())
                            .context("invalid or empty stroke")?
                    }
                    _ => bail!("a connector needs both a source and a destination item"),
                };
                let identity = item.id.to_string();
                let mut commands = Vec::new();
                if drawing_layer
                    && let Some(layer) = groups::drawing_parent(&self.scene, &mut item, None)
                {
                    commands.push(Command::Insert(layer));
                }
                let geometry = item_json(&item);
                commands.push(Command::Insert(item));
                self.apply(commands)?;
                Ok(json!({"id":identity,"item":geometry}))
            }
            Edit {
                id: identity,
                rect: bounds,
                text,
                name,
                transform,
            } => {
                let identity = id(&identity)?;
                let item = self
                    .scene
                    .get(identity)
                    .context("item does not exist")?
                    .clone();
                ensure!(
                    text.as_ref()
                        .is_none_or(|text| text.len() <= moth_scene::MAX_NOTE_BYTES),
                    "note exceeds the text limit"
                );
                let mut commands = Vec::new();
                if let Some(name) = name {
                    ensure!(!item.is_group(), "rename groups with group-edit");
                    let mut changed = item.clone();
                    changed.name = name;
                    commands.extend([Command::Remove(identity), Command::Insert(changed)]);
                }
                if let Some(bounds) = bounds {
                    commands.push(Command::SetRect {
                        id: identity,
                        rect: rect(bounds)?,
                    });
                }
                let mut t = item.transform;
                if let Some(p) = &transform {
                    if item.note().is_some() && p.note_wrap == Some(true) && t.note_font_size == 0.
                    {
                        t.note_font_size = item.note_font_size();
                    }
                    macro_rules! patch { ($($field:ident),*) => { $(if let Some(value) = p.$field { t.$field = value; })* }; }
                    patch!(
                        rotation,
                        opacity,
                        grayscale,
                        note_font_size,
                        note_wrap,
                        note_markup,
                        note_color,
                        flip,
                        content_offset,
                        content_scale,
                        content_rotation
                    );
                    if let Some(code) = p.sampling {
                        t.sampling = Sampling::from_code(code).context("sampling must be 0..3")?;
                    }
                    if let Some(mark) = &p.image_mark {
                        ensure!(item.blob().is_some(), "image marks require an image");
                        t.image_mark = ImageMark::ALL
                            .into_iter()
                            .find(|candidate| candidate.name() == mark)
                            .context(
                                "image-mark must be none, star, diamond, yellow, blue or green",
                            )?;
                    }
                    let mut composition = t.composition;
                    if let Some(overlay) = p.overlay.as_deref() {
                        match overlay {
                            "off" => composition.set_visible(false),
                            "toggle" => composition.set_visible(!composition.enabled),
                            "cycle" => composition.cycle(),
                            names => {
                                let mut guides = 0;
                                for name in names.split(',') {
                                    let guide = moth_scene::Guide::ALL
                                        .iter()
                                        .copied()
                                        .find(|guide| guide.name() == name.trim())
                                        .with_context(|| {
                                            format!("unknown composition guide: {name}")
                                        })?;
                                    guides |= guide.bit();
                                }
                                composition.guides = guides;
                                composition.set_visible(true);
                            }
                        }
                    }
                    if let Some(columns) = p.overlay_columns {
                        composition.grid[0] = columns;
                        if composition.guides == moth_scene::Guide::Squares.bit() {
                            composition.square_count = columns;
                        }
                    }
                    if let Some(rows) = p.overlay_rows {
                        composition.grid[1] = rows;
                    }
                    if let Some(count) = p.overlay_square_count {
                        composition.square_count = count;
                    }
                    if let Some(turn) = p.overlay_turn {
                        composition.turn = turn;
                    }
                    if let Some(mirror) = p.overlay_mirror {
                        composition.mirror = mirror;
                    }
                    if let Some(inscribed) = p.overlay_inscribed {
                        composition.inscribed = inscribed;
                    }
                    if let Some(ratio) = p.overlay_ratio {
                        composition.ratio = ratio;
                    }
                    if let Some(color) = p.overlay_color {
                        ensure!(color <= 0xFF_FF_FF, "overlay-color must be an RGB color");
                        let [_, r, g, b] = color.to_be_bytes();
                        composition.color = [r, g, b];
                    }
                    if let Some(opacity) = p.overlay_opacity {
                        composition.opacity = opacity;
                    }
                    ensure!(composition.valid(), "invalid composition guide settings");
                    ensure!(
                        p.overlay.is_none() && composition == t.composition
                            || item.blob().is_some(),
                        "composition guides require an image"
                    );
                    t.composition = composition;
                    if let Some(code) = p.note_color {
                        ensure!(
                            code < moth_scene::NOTE_COLORS,
                            "note-color must be 0..{}",
                            moth_scene::NOTE_COLORS
                        );
                    }
                }
                if bounds.is_none()
                    && let Some(body) = item.note()
                    && (text.is_some()
                        || t.note_font_size != item.transform.note_font_size
                        || t.note_wrap != item.transform.note_wrap
                        || t.note_markup != item.transform.note_markup)
                {
                    if t.note_font_size == 0. {
                        t.note_font_size = item.note_font_size();
                    }
                    ensure!(t.valid(), "invalid transform");
                    let [w, h] = self.measure_note(
                        text.as_deref().unwrap_or(body),
                        t.note_font_size,
                        t.note_wrap.then_some(item.rect.width),
                        t.note_markup,
                        t.note_kind,
                    );
                    commands.push(Command::SetRect {
                        id: identity,
                        rect: rect([item.rect.x, item.rect.y, w, h])?,
                    });
                }
                if let Some(text) = text {
                    commands.push(Command::SetText { id: identity, text });
                }
                ensure!(t.valid(), "invalid transform");
                if t != item.transform {
                    commands.push(Command::SetTransform {
                        id: identity,
                        transform: t,
                    });
                }
                self.apply(commands)
            }
            Layout {
                mode,
                ids,
                gap,
                order,
                count,
            } => {
                ensure!(
                    gap.is_finite() && (0. ..=10000.).contains(&gap),
                    "gap must be 0..10000"
                );
                let mut items = self.selected(&ids, true)?;
                let layers: HashSet<_> = items
                    .iter()
                    .filter(|i| i.is_drawing_layer())
                    .map(|i| i.id)
                    .collect();
                items.retain(|i| arrange::layout_unit(&self.scene, i, |id| layers.contains(&id)));
                match order.as_deref().unwrap_or("z") {
                    "z" => {}
                    "name" => items.sort_by(|a, b| arrange::by_name(a, b)),
                    "time" => items.sort_by_key(|i| i.id),
                    "path" => items.sort_by(|a, b| arrange::by_path(a, b)),
                    _ => bail!("order must be z, name, time or path"),
                }
                let mode = match mode.as_str() {
                    "horizontal" => arrange::Arrange::Horizontal,
                    "vertical" => arrange::Arrange::Vertical,
                    "grid" => arrange::Arrange::Grid,
                    "optimal" => arrange::Arrange::Optimal,
                    _ => bail!("layout must be horizontal, vertical, grid or optimal"),
                };
                let commands = if let Some(count) = count {
                    ensure!(
                        count > 0
                            && matches!(
                                mode,
                                arrange::Arrange::Horizontal | arrange::Arrange::Vertical
                            ),
                        "count needs horizontal/vertical and must be positive"
                    );
                    arrange::counted(&items, mode, count, gap)
                } else {
                    arrange::arrange(
                        &items,
                        mode,
                        gap,
                        arrange::FreeRectChoice::BestShortSide,
                        arrange::GuillotineSplit::ShorterLeftoverAxis,
                    )
                };
                let commands = arrange::move_drawings(&self.scene, commands);
                ensure!(
                    items.is_empty() || !commands.is_empty(),
                    "layout exceeds geometry limits"
                );
                self.apply(commands)
            }
            Align { mode, ids } => {
                let mode = match mode.as_str() {
                    "left" => arrange::Align::Left,
                    "right" => arrange::Align::Right,
                    "top" => arrange::Align::Top,
                    "bottom" => arrange::Align::Bottom,
                    "horizontal" => arrange::Align::Horizontal,
                    "vertical" => arrange::Align::Vertical,
                    "stack" => arrange::Align::Stack,
                    _ => bail!("unknown alignment"),
                };
                let items: Vec<_> = self
                    .selected(&ids, true)?
                    .into_iter()
                    .filter(|i| !i.is_group())
                    .collect();
                self.apply(arrange::align(&items, mode))
            }
            Normalize { mode, ids } => {
                let items: Vec<_> = self
                    .selected(&ids, true)?
                    .into_iter()
                    .filter(|i| !i.is_group())
                    .collect();
                let mode = match mode.as_str() {
                    "width" => arrange::Normalize::Width,
                    "height" => arrange::Normalize::Height,
                    "size" => arrange::Normalize::Size,
                    "area" => arrange::Normalize::Area,
                    _ => bail!(
                        "normalize must be width, height, size or area; use reset normalize for pixel scale"
                    ),
                };
                self.apply(arrange::normalize(&items, mode))
            }
            Scale { factor, ids } => {
                ensure!(
                    factor.is_finite() && factor > 0.,
                    "scale factor must be positive"
                );
                let items: Vec<_> = self
                    .selected(&ids, true)?
                    .into_iter()
                    .filter(|i| !i.is_group())
                    .collect();
                let commands = arrange::scale(&items, factor);
                ensure!(
                    items.is_empty() || !commands.is_empty(),
                    "scale exceeds geometry limits"
                );
                self.apply(commands)
            }
            Move { delta, ids } => self.translate(&ids, Some(delta), false),
            MoveToFrameEdge {
                edge,
                frame: [x, y, width, height],
                ids,
            } => {
                let items = self.selected(&ids, true)?;
                let frame = moth_scene::Rect {
                    x,
                    y,
                    width,
                    height,
                };
                let commands = arrange::move_to_frame_edge(&items, frame, edge)
                    .context("invalid frame or translation exceeds scene limits")?;
                self.apply(commands)
            }
            Duplicate { delta, ids } => self.translate(&ids, delta, true),
            Delete { ids } => {
                ensure!(!ids.is_empty(), "delete requires explicit ids");
                let mut items = self.selected(&ids, true)?;
                items.sort_by_key(|i| std::cmp::Reverse(self.scene.ancestors(i.id).count()));
                self.apply(items.iter().map(|i| Command::Remove(i.id)).collect())
            }
            SnapGrid { step, ids } => {
                ensure!(
                    step.is_finite() && (1. ..=10000.).contains(&step),
                    "grid step must be 1..10000"
                );
                let items = self.selected(&ids, true)?;
                let Some(first) = items.first() else {
                    return Ok(self.feedback(&[]));
                };
                let delta =
                    crate::app::snap::grid_delta(moth_scene::footprint(first), [0., 0.], step);
                let commands = arrange::translate(&items, delta, false, self.top().as_ref());
                ensure!(
                    !commands.is_empty(),
                    "snapped position exceeds scene limits"
                );
                self.apply(commands)
            }
            GroupOrigin { ids } => {
                let selected = self
                    .selected(&ids, false)?
                    .iter()
                    .map(|item| item.id)
                    .collect();
                self.apply(groups::by_origin(&self.scene, &selected))
            }
            Group { ids, title, color } => {
                ensure!(!ids.is_empty(), "group requires explicit ids");
                let selected = self.selected(&ids, true)?.iter().map(|i| i.id).collect();
                let (identity, mut commands) = groups::create(&self.scene, &selected)
                    .context("cannot group this selection")?;
                commands.push(Command::SetGroup {
                    id: identity,
                    group: moth_scene::Group { title, color },
                });
                self.apply(commands)?;
                Ok(
                    json!({"id":identity.to_string(),"item":self.scene.get(identity).map(item_json)}),
                )
            }
            Ungroup { ids } => {
                ensure!(!ids.is_empty(), "ungroup requires explicit ids");
                let selected = self.selected(&ids, true)?.iter().map(|i| i.id).collect();
                self.apply(groups::dissolve(&self.scene, &selected))
            }
            GroupEdit {
                id: identity,
                title,
                color,
            } => self.apply(vec![Command::SetGroup {
                id: id(&identity)?,
                group: moth_scene::Group { title, color },
            }]),
            Parent {
                id: identity,
                parent,
            } => {
                let child = id(&identity)?;
                let parent = parent.as_deref().map(id).transpose()?;
                if let Some(anchor) = parent
                    && self.scene.get(anchor).is_some_and(|i| !i.is_group())
                {
                    ensure!(
                        anchor != child && self.scene.get(child).is_some(),
                        "invalid child"
                    );
                    let (_, commands) =
                        groups::attach(&self.scene, anchor, &HashSet::from([child]))
                            .context("invalid hierarchy")?;
                    self.apply(commands)
                } else {
                    self.apply(vec![Command::SetParent { id: child, parent }])
                }
            }
            Order { mode, ids } => {
                ensure!(!ids.is_empty(), "order requires explicit ids");
                let items = self.selected(&ids, false)?;
                ensure!(
                    items.iter().all(|i| !i.is_group()),
                    "order individual images/notes; group layering is derived"
                );
                let selected = items.iter().map(|i| i.id).collect();
                let (front, extreme) = match mode.as_str() {
                    "raise" => (true, false),
                    "lower" => (false, false),
                    "top" => (true, true),
                    "bottom" => (false, true),
                    _ => bail!("order must be raise, lower, top or bottom"),
                };
                self.apply(arrange::reorder(&self.scene, &selected, front, extreme))
            }
            Reset { mode, ids } => {
                let ids = self
                    .selected(&ids, true)?
                    .iter()
                    .filter(|i| i.blob().is_some())
                    .map(|i| i.id)
                    .collect();
                let mode = match mode.as_str() {
                    "scale" => moth_platform::export::Geometry::Scale,
                    "normalize" => moth_platform::export::Geometry::Normalize,
                    "crop" => moth_platform::export::Geometry::Crop,
                    "all" => moth_platform::export::Geometry::All,
                    _ => bail!("reset must be scale, normalize, crop or all"),
                };
                self.request(Request::OriginalGeometry { ids, mode })
            }
            Undo => self.request(Request::Undo),
            Redo => self.request(Request::Redo),
            GifInfo { id: identity } => {
                let source =
                    moth_platform::export::gif_source(&self.scene, &self.sources, id(&identity)?)?;
                let delays = moth_io::gif_animation::timeline(self.storage.as_ref(), source)?
                    .context("item has no GIF animation")?;
                let delays_ms = delays
                    .iter()
                    .map(|delay| delay.as_millis() as u64)
                    .collect::<Vec<_>>();
                Ok(
                    json!({"frames":delays_ms.len(),"delays_ms":delays_ms,"duration_ms":delays_ms.iter().sum::<u64>()}),
                )
            }
            GifFrame {
                id: identity,
                frame,
                path,
                at,
            } => {
                let index = frame
                    .checked_sub(1)
                    .context("GIF frames are numbered from 1")?;
                let id = id(&identity)?;
                let source = moth_platform::export::gif_source(&self.scene, &self.sources, id)?;
                if let Some(path) = path {
                    ensure!(!dry_run, "export is disabled in dry-run");
                    ensure!(at.is_none(), "at is only for adding the frame to the board");
                    return self.request(Request::Export(
                        moth_platform::export::Target::GifFrame { id, index, path },
                    ));
                }
                let pixels = moth_io::gif_animation::Reader::default().frame(
                    self.storage.as_ref(),
                    source,
                    index,
                )?;
                let (handle, decoded) =
                    self.storage
                        .stage_preview(pixels.width(), pixels.height(), pixels.as_raw())?;
                let at = at.unwrap_or_else(|| self.next_anchor());
                let mut item = Item::image(
                    decoded.hash,
                    rect([
                        at[0],
                        at[1],
                        decoded.original[0] as f32,
                        decoded.original[1] as f32,
                    ])?,
                    self.top().as_ref(),
                );
                item.name = format!("frame-{frame}");
                let identity = item.id;
                self.request(Request::apply(Command::Insert(item), Some(handle)))?;
                Ok(
                    json!({"id":identity.to_string(),"item":self.scene.get(identity).map(item_json)}),
                )
            }
            Export {
                kind,
                path,
                ids,
                side,
                region,
                with_overlays,
                overwrite,
                image_format,
            } => {
                ensure!(!dry_run, "export is disabled in dry-run");
                ensure!(
                    !with_overlays || matches!(kind.as_str(), "scene" | "edited-images"),
                    "with-overlays requires scene or edited-images export"
                );
                let ids = if ids.is_empty() && kind != "original" {
                    Vec::new()
                } else {
                    self.selected(&ids, false)?
                        .iter()
                        .map(|item| item.id)
                        .collect()
                };
                use moth_platform::export::{EditedImageFormat, Target};
                ensure!(
                    image_format.is_none() || kind == "edited-images",
                    "image-format requires edited-images export"
                );
                let format = match image_format.as_deref() {
                    None | Some("png") => EditedImageFormat::Png,
                    Some("jpg" | "jpeg") => EditedImageFormat::Jpeg,
                    _ => bail!("image-format must be png, jpg or jpeg"),
                };
                ensure!(
                    !overwrite || !matches!(kind.as_str(), "originals" | "edited-images"),
                    "overwrite requires a single export file"
                );
                ensure!(
                    region.is_none() || kind != "edited-images",
                    "edited-images uses each item's crop"
                );
                let target = match kind.as_str() {
                    "scene" => Target::Scene {
                        path,
                        ids,
                        side,
                        region: region.map(rect).transpose()?,
                        with_overlays,
                        overwrite,
                    },
                    "edited-images" => Target::EditedImages {
                        directory: path,
                        ids,
                        side,
                        with_overlays,
                        format,
                    },
                    "originals" => Target::Originals {
                        directory: path,
                        ids,
                    },
                    "archive" => Target::Archive {
                        path,
                        ids,
                        overwrite,
                    },
                    "original" => {
                        ensure!(ids.len() == 1, "original needs one image id");
                        Target::Original {
                            path,
                            id: ids[0],
                            overwrite,
                        }
                    }
                    _ => bail!(
                        "export kind must be scene, edited-images, original, originals or archive"
                    ),
                };
                self.request(Request::Export(target))
            }
            PixelInfo {
                id: identity,
                point,
            } => self.request(Request::Export(moth_platform::export::Target::Info {
                id: id(&identity)?,
                point,
            })),
        }
    }
    fn top(&self) -> Option<FractionalIndex> {
        self.scene.items().map(|i| i.z.clone()).max()
    }
    fn translate(
        &mut self,
        ids: &[String],
        delta: Option<[f32; 2]>,
        duplicate: bool,
    ) -> Result<Value> {
        let items = self.selected(ids, true)?;
        let delta = delta.unwrap_or_else(|| {
            let anchor = self.next_anchor();
            let start = items
                .iter()
                .map(|item| moth_scene::footprint(item).x)
                .reduce(f32::min)
                .unwrap_or(anchor[0]);
            [anchor[0] - start, 0.]
        });
        let commands = arrange::translate(&items, delta, duplicate, self.top().as_ref());
        ensure!(
            items.is_empty() || !commands.is_empty(),
            "translation exceeds geometry limits"
        );
        let inserted: Vec<_> = commands
            .iter()
            .filter_map(|c| match c {
                Command::Insert(i) => Some(i.id.to_string()),
                _ => None,
            })
            .collect();
        let mut result = self.apply(commands)?;
        result["inserted"] = json!(inserted);
        Ok(result)
    }
}
