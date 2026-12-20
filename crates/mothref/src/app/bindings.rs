// SPDX-License-Identifier: GPL-3.0-or-later
//! One bounded action inventory for dispatch, persisted chords and every shortcut label.
use egui::Key;
use moth_scene::ImageMark;
use moth_ui::{Text, icons::Icon};
use std::collections::{BTreeMap, HashSet};

macro_rules! actions {
    ($($id:ident, $label:ident, $default:literal, $icon:expr;)+) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub(super) enum Action { $($id,)+ }
        pub(super) const ACTIONS: &[Action] = &[$(Action::$id,)+];
        impl Action {
            pub fn id(self) -> &'static str { match self { $(Self::$id => stringify!($id),)+ } }
            pub fn label(self) -> Text { match self { $(Self::$id => Text::$label,)+ } }
            pub fn icon(self) -> Option<moth_ui::icons::Icon> { match self { $(Self::$id => $icon,)+ } }
            fn default(self) -> &'static str { match self { $(Self::$id => $default,)+ } }
        }
    }
}
actions! {
    Palette, CommandPalette, "Cmd+K", None;
    Shortcuts, CheatSheet, "Slash", None;
    BindingSettings, Shortcuts, "", None;
    New, NewBoard, "Cmd+N", Some(moth_ui::icons::Icon::Plus);
    OpenBackup, OpenBackup, "", None;
    Open, Open, "", Some(moth_ui::icons::Icon::Folder);
    Images, InsertImages, "", Some(moth_ui::icons::Icon::ImagePlus);
    ZipFiles, ImportZip, "", None;
    PdfFiles, ImportPdf, "", None;
    PdfAdd, PdfAddPages, "", None;
    PdfCancel, Cancel, "", None;
    PdfAll, SelectAll, "", None;
    PdfNone, Deselect, "", None;
    Save, Save, "Cmd+S", Some(moth_ui::icons::Icon::Save);
    Library, Library, "Cmd+L", Some(moth_ui::icons::Icon::Home);
    CloseTab, CloseTab, "Cmd+W", Some(moth_ui::icons::Icon::Close);
    NextTab, NextTab, "Cmd+Tab", None;
    Paste, Paste, "Cmd+V", Some(moth_ui::icons::Icon::Paste);
    Undo, Undo, "Cmd+Z", Some(moth_ui::icons::Icon::Undo);
    Redo, Redo, "Cmd+Y", Some(moth_ui::icons::Icon::Redo);
    ToggleSnapPoints, SnapGrid, "", Some(moth_ui::icons::Icon::Grid);
    ToggleView, ToggleView, "Tab", Some(moth_ui::icons::Icon::Image);
    Overlay, Overlay, "Cmd+T", Some(moth_ui::icons::Icon::Overlay);
    Pin, OnTop, "Cmd+Shift+T", Some(moth_ui::icons::Icon::Pin);
    ClickThrough, ClickThrough, "", None;
    OverlaySelection, OverlaySelection, "", None;
    Bottom, OnBottom, "", None;
    LockWindow, LockWindowPosition, "", None;
    ResizeSelection, ResizeSelection, "", None;
    ResizeAll, ResizeAll, "", None;
    OpacityUp, OpacityUp, "Cmd+Alt+ArrowUp", None;
    OpacityDown, OpacityDown, "Cmd+Alt+ArrowDown", None;
    MoveWindow, MoveWindow, "Cmd+Shift+M", None;
    Fullscreen, Fullscreen, "F11", None;
    Minimize, Minimize, "", Some(moth_ui::icons::Icon::Minus);
    Maximize, Maximize, "", Some(moth_ui::icons::Icon::Maximize);
    Settings, Settings, "Cmd+O", Some(moth_ui::icons::Icon::Settings);
    Deselect, Deselect, "", None;
    SelectAll, SelectAll, "Cmd+A", None;
    Select, Select, "V", Some(moth_ui::icons::Icon::Select);
    Fit, Fit, "Home", Some(moth_ui::icons::Icon::Fit);
    Focus, FitSelection, "Space", Some(moth_ui::icons::Icon::Fit);
    Previous, PreviousImage, "PageUp", None;
    Next, NextImage, "PageDown", None;
    ZoomIn, ZoomIn, "Equal", Some(moth_ui::icons::Icon::Plus);
    ZoomOut, ZoomOut, "Minus", Some(moth_ui::icons::Icon::Minus);
    ZoomReset, ZoomReset, "", None;
    PanLeft, PanLeft, "A", None;
    PanRight, PanRight, "D", None;
    PanUp, PanUp, "W", None;
    PanDown, PanDown, "S", None;

    ResetCamera, ResetCamera, "", None;
    Note, AddNote, "", Some(moth_ui::icons::Icon::Plus);
    AddLabel, AddLabel, "", None;
    AddList, AddList, "", Some(moth_ui::icons::Icon::List);
    Delete, Delete, "Delete", Some(moth_ui::icons::Icon::Trash);
    Duplicate, Duplicate, "Cmd+D", Some(moth_ui::icons::Icon::Duplicate);
    RotateCw, RotateCw, "R", Some(moth_ui::icons::Icon::RotateCw);
    RotateCcw, RotateCcw, "Shift+R", Some(moth_ui::icons::Icon::RotateCcw);
    FlipHorizontal, FlipHorizontal, "Shift+H", Some(moth_ui::icons::Icon::FlipHorizontal);
    FlipVertical, FlipVertical, "Shift+V", Some(moth_ui::icons::Icon::FlipVertical);
    ResetTransform, ResetTransform, "Shift+0", None;
    ResetCrop, ResetCrop, "", None;
    NudgeLeft, NudgeLeft, "ArrowLeft", None;
    NudgeRight, NudgeRight, "ArrowRight", None;
    NudgeUp, NudgeUp, "ArrowUp", None;
    NudgeDown, NudgeDown, "ArrowDown", None;
    NudgeLeftFast, NudgeLeftFast, "Cmd+Shift+ArrowLeft", None;
    NudgeRightFast, NudgeRightFast, "Cmd+Shift+ArrowRight", None;
    NudgeUpFast, NudgeUpFast, "Cmd+Shift+ArrowUp", None;
    NudgeDownFast, NudgeDownFast, "Cmd+Shift+ArrowDown", None;
    FrameLeft, FrameLeft, "Shift+ArrowLeft", Some(moth_ui::icons::Icon::FrameLeft);
    FrameRight, FrameRight, "Shift+ArrowRight", Some(moth_ui::icons::Icon::FrameRight);
    FrameTop, FrameTop, "Shift+ArrowUp", Some(moth_ui::icons::Icon::FrameTop);
    FrameBottom, FrameBottom, "Shift+ArrowDown", Some(moth_ui::icons::Icon::FrameBottom);
    BringFront, BringFront, "", None;
    SendBack, SendBack, "", None;
    BringForward, BringForward, "", None;
    SendBackward, SendBackward, "", None;
    Horizontal, Horizontal, "", Some(moth_ui::icons::Icon::ArrangeHorizontal);
    Vertical, Vertical, "", Some(moth_ui::icons::Icon::ArrangeVertical);
    Grid, Grid, "", Some(moth_ui::icons::Icon::ArrangeGrid);
    ToggleGrid, ToggleGrid, "Cmd+Quote", None;
    ToggleSnapGrid, ToggleSnapGrid, "Cmd+Shift+Quote", None;
    Optimal, Optimal, "", Some(moth_ui::icons::Icon::ArrangeOptimal);
    ArrangeName, ArrangeName, "", None;
    ArrangeTime, ArrangeTime, "", None;
    ArrangePath, ArrangePath, "", None;
    PackFit, PackFit, "", Some(moth_ui::icons::Icon::ArrangeOptimal);
    NormalizeWidth, NormalizeWidth, "", None;
    NormalizeHeight, NormalizeHeight, "", None;
    NormalizeSize, NormalizeSize, "", None;
    NormalizeArea, NormalizeArea, "", None;
    AlignLeft, AlignLeft, "", None;
    AlignRight, AlignRight, "", None;
    AlignTop, AlignTop, "", None;
    AlignBottom, AlignBottom, "", None;
    Stack, Stack, "", None;
    Lock, LockCanvas, "", None;
    Grayscale, CanvasGrayscale, "", None;
    MoveDrag, MoveDrag, "Mouse1", None;
    ExtendDrag, ExtendDrag, "Shift+Mouse1", None;
    ToggleDrag, ToggleDrag, "Cmd+Mouse1", None;
    DuplicateDrag, DuplicateDrag, "Alt+Mouse1", None;
    PanDrag, PanDrag, "Mouse3", None;
    PanSpaceDrag, PanSpaceDrag, "Space+Mouse1", None;
    PanAltDrag, PanAltDrag, "", None;
    ZoomDrag, ZoomDrag, "Cmd+Mouse3", None;
    SaveAndClose, SaveClose, "", Some(moth_ui::icons::Icon::Save);
    Discard, Close, "", Some(moth_ui::icons::Icon::Close);
    KeepOpen, Cancel, "", None;
    CancelDialog, Cancel, "", None;
    ContinueConversion, ContinueConversion, "", None;
    SaveConversion, SaveAsMoth, "", Some(moth_ui::icons::Icon::Save);
    DismissRecovery, DiscardRecovery, "", None;
    RestoreRecovery, RestoreRecovery, "", None;
    DismissBoardBusy, Close, "", None;
    CancelArrange, Cancel, "", None;
    AddedHorizontal, Horizontal, "", Some(moth_ui::icons::Icon::ArrangeHorizontal);
    AddedVertical, Vertical, "", Some(moth_ui::icons::Icon::ArrangeVertical);
    AddedGrid, Grid, "", Some(moth_ui::icons::Icon::ArrangeGrid);
    AddedOptimal, Optimal, "", Some(moth_ui::icons::Icon::ArrangeOptimal);
    UndoAdded, Undo, "", Some(moth_ui::icons::Icon::Undo);
    DismissAdded, ToastDismiss, "", Some(moth_ui::icons::Icon::Close);
    CloseWindow, CloseWindow, "", Some(moth_ui::icons::Icon::Close);
    EditNote, EditNote, "Enter", Some(moth_ui::icons::Icon::List);
    EditItem, EditItem, "", Some(moth_ui::icons::Icon::Crop);
    ApplyItem, ApplyItem, "", None;
    CancelItem, CancelItem, "", None;
    ArrangeOptions, ArrangeOptions, "", Some(moth_ui::icons::Icon::ArrangeOptimal);
    ScaleApply, ScaleApply, "", None;
    DistributeHorizontal, DistributeHorizontal, "", None;
    DistributeVertical, DistributeVertical, "", None;
    ResetRotation, ResetRotation, "", None;
    ResetFlip, ResetFlip, "", None;
    ResetScale, ResetScale, "", None;
    NormalizeScale, NormalizeScale, "", None;
    SampleColor, SampleColor, "", Some(moth_ui::icons::Icon::Pointer);
    PickScreen, PickScreenColor, "", Some(moth_ui::icons::Icon::Pointer);
    CoordinatePicker, CoordinatePicker, "", Some(moth_ui::icons::Icon::Pointer);
    Export, Export, "", Some(moth_ui::icons::Icon::Folder);
    ExportScene, ExportScene, "", Some(moth_ui::icons::Icon::Image);
    ExportEditedImages, ExportSeparateImages, "", Some(Icon::Folder);
    ExportEditedImage, ExportEditedImage, "", Some(Icon::Image);
    ExportSelection, ExportSelection, "", Some(moth_ui::icons::Icon::Select);
    ExportOriginal, ExportOriginal, "", Some(moth_ui::icons::Icon::OpenExternal);
    ExportOriginals, ExportOriginals, "", Some(moth_ui::icons::Icon::Folder);
    ExportZip, ExportZip, "", Some(moth_ui::icons::Icon::Save);
    SamplingDefault, SamplingDefault, "", None;
    SamplingSmooth, SamplingSmooth, "", None;
    SamplingNearest, SamplingNearest, "", None;
    SamplingAutomatic, SamplingAutomatic, "", None;
    OpenOriginal, OpenOriginal, "", Some(moth_ui::icons::Icon::OpenExternal);
    OpenSource, OpenSource, "", Some(moth_ui::icons::Icon::Folder);
    ColorGamut, ColorGamut, "", Some(moth_ui::icons::Icon::Palette);
    GamutRefresh, GamutRefresh, "", None;
    GamutWindows, GamutWindows, "", None;
    GamutCells, GamutCells, "", None;
    GamutShares, GamutShares, "", None;
    GamutSortShare, GamutSortShare, "", None;
    GamutSortWarm, GamutSortWarm, "", None;
    GamutSortLight, GamutSortLight, "", None;
    GamutSortHue, GamutSortHue, "", None;
    GamutSortSaturation, GamutSortSaturation, "", None;
    CopyImage, CopyImage, "", None;
    GifPlay, GifPlay, "", None;
    GifPrevious, GifPrevious, "", None;
    GifNext, GifNext, "", None;
    GifLoop, GifLoop, "", None;
    GifCopy, GifCopy, "", None;
    GifAdd, GifAdd, "", None;
    ClearDiskCache, ClearDiskCache, "", Some(moth_ui::icons::Icon::Close);
    ShellIntegration, InstallShellIntegration, "", None;
    UpdateDownload, UpdateDownload, "", None;
    UpdateInstall, UpdateInstall, "", None;
    UpdateLater, UpdateLater, "", None;
    UpdateSkip, UpdateSkip, "", None;
    UpdateWhatsNew, UpdateWhatsNew, "", None;
    UpdateShowOffer, UpdateAvailable, "", None;
    WindowBar, WindowControls, "", None;
    GroupOrigin, GroupOrigin, "", None;
    Group, GroupSelection, "Cmd+G", None;
    Ungroup, Ungroup, "Cmd+Shift+G", None;
    EnterGroup, EnterGroup, "", None;
    RenameGroup, RenameGroup, "F2", None;
    GroupNeutral, GroupNeutral, "", None;
    GroupSage, GroupSage, "", None;
    GroupAmber, GroupAmber, "", None;
    GroupSky, GroupSky, "", None;
    GroupWing, GroupWing, "", None;
    GroupLilac, GroupLilac, "", None;
    GroupCustom, GroupCustom, "", None;
    ApplyGroupColor, ApplyItem, "", None;
    CancelGroupColor, Cancel, "", None;
    Layers, Layers, "", None;
    DrawingSession, DrawingSession, "F5", None;
    NoteTitle, NoteTitle, "", None;
    NoteQuote, NoteQuote, "", None;
    NoteCode, NoteCode, "", Some(Icon::Code);
    NoteCenter, NoteCenter, "", None;
    NoteCopyStyle, NoteCopyStyle, "", Some(Icon::Duplicate);
    NotePasteStyle, NotePasteStyle, "", Some(Icon::Paste);
    ParentFirst, ParentFirst, "", None;
    SoloGroup, SoloGroup, "", Some(Icon::Expand);
    LeaveSolo, LeaveSolo, "", None;
    NoteInsertLink, NoteInsertLink, "", Some(Icon::OpenExternal);
    AddHeading, AddHeading, "", Some(Icon::Heading);
    CloseGroup, CloseGroup, "", Some(Icon::Locked);
    NoteHeading, NoteHeading, "", Some(moth_ui::icons::Icon::Heading);
    NoteBullet, NoteBullet, "", Some(moth_ui::icons::Icon::List);
    NoteNumbered, NoteNumbered, "", Some(moth_ui::icons::Icon::NumberedList);
    NoteChecklist, NoteChecklist, "", Some(moth_ui::icons::Icon::Checklist);
    NoteBold, NoteBold, "Cmd+B", Some(moth_ui::icons::Icon::Bold);
    NoteItalic, NoteItalic, "Cmd+I", Some(moth_ui::icons::Icon::Italic);
    NoteUnderline, NoteUnderline, "Cmd+U", Some(moth_ui::icons::Icon::Underline);
    NoteStrike, NoteStrike, "Cmd+Shift+X", Some(moth_ui::icons::Icon::Strike);
    NoteHighlight, NoteHighlight, "Cmd+Shift+H", Some(moth_ui::icons::Icon::Highlight);
    NoteColorDefault, NoteColorDefault, "", None;
    NoteColorYellow, NoteColorYellow, "", None;
    NoteColorPink, NoteColorPink, "", None;
    NoteColorBlue, NoteColorBlue, "", None;
    NoteColorGreen, NoteColorGreen, "", None;
    NoteColorPurple, NoteColorPurple, "", None;
    NoteColorOrange, NoteColorOrange, "", None;
    NoteColorGray, NoteColorGray, "", None;
    ConfigureComposition, ConfigureComposition, "", Some(Icon::Grid);
    ToggleComposition, ToggleComposition, "Cmd+Alt+G", None;
    CycleComposition, CycleComposition, "Cmd+Alt+Shift+G", None;
    UpdateComposition, ConfigureComposition, "", None;
    CancelComposition, Close, "", Some(Icon::Close);
    MarkStar, ImageMarkStar, "", Some(Icon::Star);
    MarkDiamond, ImageMarkDiamond, "", Some(Icon::Diamond);
    MarkYellow, NoteColorYellow, "", Some(Icon::Dot);
    MarkBlue, NoteColorBlue, "", Some(Icon::Dot);
    MarkGreen, NoteColorGreen, "", Some(Icon::Dot);
    MarkRemove, ImageMarkRemove, "", Some(Icon::Close);
    SaveNoteDraft, Save, "Cmd+Enter", Some(moth_ui::icons::Icon::Check);
    CancelNoteDraft, Cancel, "", Some(moth_ui::icons::Icon::Close);
    DrawPen, DrawPen, "", Some(moth_ui::icons::Icon::Pen);
    DrawMarker, DrawMarker, "", Some(moth_ui::icons::Icon::Marker);
    DrawLine, DrawLine, "", Some(moth_ui::icons::Icon::Line);
    DrawRectangle, DrawRectangle, "", Some(moth_ui::icons::Icon::Rectangle);
    DrawEllipse, DrawEllipse, "", Some(moth_ui::icons::Icon::Ellipse);
    DrawArrow, DrawArrow, "", Some(moth_ui::icons::Icon::Arrow);
    DrawConnector, DrawConnector, "", Some(Icon::Connector);
    EraseStroke, EraseStroke, "", Some(Icon::Eraser);
    CopyItemLink, CopyItemLink, "", None;
    NoteClearFormatting, NoteClearFormatting, "", None;

    FindBoard, FindBoard, "Cmd+F", None;
    ImageTags, ImageTags, "", None;
    Bookmarks, Bookmarks, "", None;
    Compare, Compare, "", None;
    HistoryBack, HistoryBack, "Cmd+Alt+ArrowLeft", None;
    HistoryForward, HistoryForward, "Cmd+Alt+ArrowRight", None;
    QuickPreview, QuickPreview, "Q", None;
    ApplyTags, ApplyTags, "", None;
    CloseReferences, CloseReferences, "", None;
    SwapImages, SwapImages, "", None;
    PickPoints, PickPoints, "", None;
    ResetCompare, ResetCompare, "", None;
    SaveView1, SaveView1, "Cmd+1", None;
    SaveView2, SaveView2, "Cmd+2", None;
    SaveView3, SaveView3, "Cmd+3", None;
    SaveView4, SaveView4, "Cmd+4", None;
    SaveView5, SaveView5, "Cmd+5", None;
    SaveView6, SaveView6, "Cmd+6", None;
    SaveView7, SaveView7, "Cmd+7", None;
    SaveView8, SaveView8, "Cmd+8", None;
    SaveView9, SaveView9, "Cmd+9", None;
    RecallView1, RecallView1, "1", None;
    RecallView2, RecallView2, "2", None;
    RecallView3, RecallView3, "3", None;
    RecallView4, RecallView4, "4", None;
    RecallView5, RecallView5, "5", None;
    RecallView6, RecallView6, "6", None;
    RecallView7, RecallView7, "7", None;
    RecallView8, RecallView8, "8", None;
    RecallView9, RecallView9, "9", None;
}
/// Backdrop colors in palette-code order.
pub(super) const GROUP_COLORS: [Action; moth_scene::GROUP_COLORS as usize] = [
    Action::GroupNeutral,
    Action::GroupSage,
    Action::GroupAmber,
    Action::GroupSky,
    Action::GroupWing,
    Action::GroupLilac,
];
impl Action {
    pub fn note_style(self) -> u8 {
        use moth_scene::span;
        match self {
            Self::NoteBold => span::BOLD,
            Self::NoteItalic => span::ITALIC,
            Self::NoteUnderline => span::UNDERLINE,
            Self::NoteStrike => span::STRIKE,
            Self::NoteHighlight => span::HIGHLIGHT,
            _ => 0,
        }
    }

    pub fn image_mark(self) -> Option<ImageMark> {
        Some(match self {
            Self::MarkStar => ImageMark::Star,
            Self::MarkDiamond => ImageMark::Diamond,
            Self::MarkYellow => ImageMark::Yellow,
            Self::MarkBlue => ImageMark::Blue,
            Self::MarkGreen => ImageMark::Green,
            Self::MarkRemove => ImageMark::None,
            _ => return None,
        })
    }
}

/// Note card swatches in palette-code order, starting with the neutral default.
pub(super) const NOTE_COLORS: [Action; moth_scene::NOTE_COLORS as usize] = [
    Action::NoteColorDefault,
    Action::NoteColorYellow,
    Action::NoteColorPink,
    Action::NoteColorBlue,
    Action::NoteColorGreen,
    Action::NoteColorPurple,
    Action::NoteColorOrange,
    Action::NoteColorGray,
];
impl Action {
    pub fn pan_direction(self) -> Option<[f32; 2]> {
        match self {
            Self::PanLeft => Some([-1., 0.]),
            Self::PanRight => Some([1., 0.]),
            Self::PanUp => Some([0., -1.]),
            Self::PanDown => Some([0., 1.]),
            _ => None,
        }
    }
    pub fn category(self) -> Text {
        use Action::*;
        match self {
            FindBoard | ImageTags | Bookmarks | Compare | HistoryBack | HistoryForward
            | QuickPreview | ApplyTags | CloseReferences | SwapImages | PickPoints
            | ResetCompare | SaveView1 | SaveView2 | SaveView3 | SaveView4 | SaveView5
            | SaveView6 | SaveView7 | SaveView8 | SaveView9 | RecallView1 | RecallView2
            | RecallView3 | RecallView4 | RecallView5 | RecallView6 | RecallView7 | RecallView8
            | RecallView9 => Text::CategoryView,
            MoveDrag | ExtendDrag | ToggleDrag | DuplicateDrag | PanDrag | PanSpaceDrag
            | PanAltDrag | ZoomDrag => Text::CategoryPointer,
            PanLeft | PanRight | PanUp | PanDown | Select | Fit | Focus | Previous | Next
            | ToggleView | ZoomIn | ZoomOut | ZoomReset | ResetCamera | Lock | Grayscale => {
                Text::CategoryView
            }
            Palette | BindingSettings | Shortcuts | New | Open | Images | Save | Library
            | CloseTab | NextTab | Overlay | Pin | Minimize | Maximize | MoveWindow
            | Fullscreen | Settings | CloseWindow | OverlaySelection | ClickThrough | Bottom
            | LockWindow | ResizeSelection | ResizeAll | OpacityUp | OpacityDown
            | ShellIntegration | WindowBar | Layers | UpdateDownload | UpdateInstall
            | UpdateLater | UpdateSkip | UpdateWhatsNew | UpdateShowOffer => Text::CategoryBoard,
            _ => Text::CategoryEdit,
        }
    }
    pub fn pointer(self) -> bool {
        matches!(
            self,
            Self::MoveDrag
                | Self::ExtendDrag
                | Self::ToggleDrag
                | Self::DuplicateDrag
                | Self::PanDrag
                | Self::PanSpaceDrag
                | Self::PanAltDrag
                | Self::ZoomDrag
        )
    }
    pub fn repeat(self) -> bool {
        matches!(
            self,
            Self::PanLeft
                | Self::PanRight
                | Self::PanUp
                | Self::PanDown
                | Self::NudgeLeft
                | Self::NudgeRight
                | Self::NudgeUp
                | Self::NudgeDown
                | Self::NudgeLeftFast
                | Self::NudgeRightFast
                | Self::NudgeUpFast
                | Self::NudgeDownFast
                | Self::ZoomIn
                | Self::ZoomOut
        )
    }
}

/// Portable primary command modifier, plus independently matched Shift and Alt.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Mods {
    pub command: bool,
    pub shift: bool,
    pub alt: bool,
    pub control: bool,
    pub super_key: bool,
}
impl Mods {
    pub fn from_egui(m: egui::Modifiers) -> Self {
        Self {
            command: m.command,
            shift: m.shift,
            alt: m.alt,
            control: m.ctrl && (!m.command || m.mac_cmd),
            super_key: false,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Trigger {
    Key(Key),
    Drag(u8, Option<Key>),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Chord {
    pub mods: Mods,
    pub trigger: Trigger,
}
impl Chord {
    pub fn parse(value: &str) -> Option<Self> {
        let mut mods = Mods::default();
        let mut key = None;
        let mut button = None;
        for part in value.split('+') {
            match part {
                "Cmd" if !mods.command => mods.command = true,
                "Shift" if !mods.shift => mods.shift = true,
                "Alt" if !mods.alt => mods.alt = true,
                "Super" if !mods.super_key => {
                    if egui::os::OperatingSystem::default() == egui::os::OperatingSystem::Mac {
                        if mods.command {
                            return None;
                        }
                        mods.command = true;
                    } else {
                        mods.super_key = true;
                    }
                }
                "Ctrl" if !mods.control => {
                    if egui::os::OperatingSystem::default() == egui::os::OperatingSystem::Mac {
                        mods.control = true;
                    } else if !mods.command {
                        mods.command = true;
                    } else {
                        return None;
                    }
                }
                "Mouse1" | "Mouse2" | "Mouse3" if button.is_none() => {
                    button = part[5..].parse().ok()
                }
                _ if key.is_none() => key = Some(Key::from_name(part)?),
                _ => return None,
            }
        }
        let trigger = match (key, button) {
            (key, Some(button)) if key != Some(Key::Escape) => Trigger::Drag(button, key),
            (Some(key), None) if key != Key::Escape => Trigger::Key(key),
            _ => return None,
        };
        Some(Self { mods, trigger })
    }
    pub fn encode(self) -> String {
        let mut parts = Vec::new();
        if self.mods.command {
            parts.push("Cmd".to_owned());
        }
        if self.mods.control {
            parts.push("Ctrl".to_owned());
        }
        if self.mods.super_key {
            parts.push("Super".to_owned());
        }
        if self.mods.shift {
            parts.push("Shift".to_owned());
        }
        if self.mods.alt {
            parts.push("Alt".to_owned());
        }
        match self.trigger {
            Trigger::Key(key) => parts.push(key.name().to_owned()),
            Trigger::Drag(button, key) => {
                if let Some(key) = key {
                    parts.push(key.name().to_owned());
                }
                parts.push(format!("Mouse{button}"));
            }
        }
        parts.join("+")
    }
    pub fn display(self) -> String {
        self.encode().replace(
            "Cmd",
            if egui::os::OperatingSystem::default() == egui::os::OperatingSystem::Mac {
                "⌘"
            } else {
                "Ctrl"
            },
        )
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Registry {
    pub entries: Vec<Option<Chord>>,
}
impl Default for Registry {
    fn default() -> Self {
        Self {
            entries: ACTIONS.iter().map(|a| Chord::parse(a.default())).collect(),
        }
    }
}
impl Registry {
    pub fn get(&self, action: Action) -> Option<Chord> {
        self.entries[action as usize]
    }
    pub fn set(&mut self, action: Action, value: &str) {
        self.entries[action as usize] = Chord::parse(value);
    }
    pub fn label(&self, action: Action) -> String {
        self.get(action).map_or_else(String::new, |chord| {
            chord
                .display()
                .replace("Slash", "/")
                .replace("Equals", "=")
                .replace("Minus", "−")
                .replace("Comma", ",")
        })
    }
    pub fn conflicts(&self) -> Vec<(Action, Action)> {
        let mut conflicts = Vec::new();
        for (index, a) in ACTIONS.iter().enumerate() {
            if let Some(chord) = self.get(*a) {
                for b in &ACTIONS[index + 1..] {
                    if let Some(other) = self.get(*b) {
                        let overlap = chord.mods == other.mods
                            && match (chord.trigger, other.trigger) {
                                (Trigger::Key(key), Trigger::Drag(_, Some(held))) => {
                                    key == held && *a != Action::Focus
                                }
                                (Trigger::Drag(_, Some(held)), Trigger::Key(key)) => {
                                    key == held && *b != Action::Focus
                                }
                                _ => false,
                            };
                        if chord == other || overlap {
                            conflicts.push((*a, *b));
                        }
                    }
                }
            }
        }
        conflicts
    }
    pub fn key(&self, key: Key, mods: Mods) -> Option<Action> {
        ACTIONS.iter().copied().find(|a| {
            self.get(*a)
                == Some(Chord {
                    mods,
                    trigger: Trigger::Key(key),
                })
        })
    }
    pub fn pointer(&self, button: u8, mods: Mods, held: &HashSet<Key>) -> Option<Action> {
        ACTIONS
            .iter()
            .copied()
            .find(|a| {
                self.get(*a).is_some_and(|chord| {
                chord.mods == mods
                    && matches!(chord.trigger, Trigger::Drag(b, key) if b == button && match key {
                        Some(key) => held.len() == 1 && held.contains(&key),
                        None => held.is_empty(),
                    })
            })
            })
            .or_else(|| {
                // Shift keeps toggle semantics unless an exact custom chord owns it.
                let chord = self.get(Action::ToggleDrag)?;
                (mods.shift
                    && !chord.mods.shift
                    && chord.mods
                        == Mods {
                            shift: false,
                            ..mods
                        }
                    && matches!(chord.trigger, Trigger::Drag(b, None) if b == button)
                    && held.is_empty())
                .then_some(Action::ToggleDrag)
            })
    }
    pub fn preferences(&self) -> BTreeMap<String, String> {
        ACTIONS
            .iter()
            .map(|a| {
                (
                    format!("binding_{}", a.id()),
                    self.get(*a).map_or_else(String::new, Chord::encode),
                )
            })
            .collect()
    }
    pub fn load(&mut self, values: &BTreeMap<String, String>) -> bool {
        let mut candidate = Self::default();
        let new_edges = [
            (Action::FrameLeft, Action::NudgeLeftFast),
            (Action::FrameRight, Action::NudgeRightFast),
            (Action::FrameTop, Action::NudgeUpFast),
            (Action::FrameBottom, Action::NudgeDownFast),
        ];
        let new_edges = new_edges
            .into_iter()
            .filter(|(edge, _)| !values.contains_key(&format!("binding_{}", edge.id())));
        for (edge, fast) in new_edges.clone() {
            candidate.entries[edge as usize] = None;
            if !values.contains_key(&format!("binding_{}", fast.id())) {
                candidate.entries[fast as usize] = None;
            }
        }
        let old_menu_bindings = values
            .get("binding_Settings")
            .is_some_and(|v| v == "Cmd+Comma")
            && values.get("binding_Open").is_some_and(|v| v == "Cmd+O");
        for action in ACTIONS {
            if old_menu_bindings && matches!(action, Action::Settings | Action::Open) {
                continue;
            }
            if let Some(value) = values.get(&format!("binding_{}", action.id())) {
                let chord = if value.is_empty() {
                    None
                } else {
                    let Some(chord) = Chord::parse(value) else {
                        return false;
                    };
                    if action.pointer() != matches!(chord.trigger, Trigger::Drag(..)) {
                        return false;
                    }
                    Some(chord)
                };
                candidate.entries[*action as usize] = chord;
            }
        }
        // Old profiles saved Shift+arrows as fast nudges. Migrate those defaults
        // and give new actions only chords which other bindings have left free.
        for (edge, fast) in new_edges {
            let shortcut = Chord::parse(edge.default());
            if candidate.get(fast) == shortcut
                || !values.contains_key(&format!("binding_{}", fast.id()))
            {
                candidate.entries[fast as usize] = Chord::parse(fast.default())
                    .filter(|chord| !candidate.entries.contains(&Some(*chord)));
            }
            if !candidate.entries.contains(&shortcut) {
                candidate.entries[edge as usize] = shortcut;
            }
        }
        // Preserve user bindings when an upgrade introduces a new default chord.
        for (left, right) in candidate.conflicts() {
            for action in [left, right] {
                if !values.contains_key(&format!("binding_{}", action.id()))
                    && super::actions::area(action) == super::actions::Area::References
                {
                    candidate.entries[action as usize] = None;
                }
            }
        }
        if !candidate.conflicts().is_empty() {
            return false;
        }
        *self = candidate;
        true
    }
    /// Navigation-only compatibility presets never claim missing screenshot actions.
    pub fn preset(&self, pure: bool) -> Self {
        let mut next = self.clone();
        for (a, chord) in [
            (Action::PanSpaceDrag, "Space+Mouse1"),
            (Action::Focus, "Space"),
            (Action::PanDrag, "Mouse3"),
        ] {
            next.set(a, chord);
        }
        if pure {
            for (a, chord) in [
                (Action::PanAltDrag, "Alt+Mouse1"),
                (Action::DuplicateDrag, "Cmd+Alt+Mouse1"),
                (Action::Previous, "ArrowLeft"),
                (Action::Next, "ArrowRight"),
                (Action::BringFront, "ArrowUp"),
                (Action::SendBack, "ArrowDown"),
                (Action::NudgeLeft, "Alt+ArrowLeft"),
                (Action::NudgeRight, "Alt+ArrowRight"),
                (Action::NudgeUp, "Alt+ArrowUp"),
                (Action::NudgeDown, "Alt+ArrowDown"),
            ] {
                next.set(a, chord);
            }
        } else {
            for a in [
                Action::PanAltDrag,
                Action::DuplicateDrag,
                Action::NudgeLeft,
                Action::NudgeRight,
                Action::NudgeUp,
                Action::NudgeDown,
                Action::Previous,
                Action::Next,
                Action::BringFront,
                Action::SendBack,
            ] {
                next.set(a, a.default());
            }
        }
        next
    }
    pub fn publish(&self, ctx: &egui::Context) {
        let changed = ctx.data_mut(|data| {
            let last = data
                .get_temp_mut_or_default::<Option<Self>>(egui::Id::unique("published_bindings"));
            if last.as_ref() == Some(self) {
                return false;
            }
            *last = Some(self.clone());
            true
        });
        if !changed {
            return;
        }
        moth_ui::set_shortcuts(
            ctx,
            ACTIONS
                .iter()
                .map(|a| (a.label(), self.label(*a)))
                .collect(),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn edge_shortcuts_migrate_old_defaults_and_preserve_custom_bindings() {
        let mut registry = Registry::default();
        assert!(registry.load(&BTreeMap::from([
            ("binding_NudgeLeftFast".into(), "Shift+ArrowLeft".into()),
            (
                "binding_NudgeRightFast".into(),
                "Alt+Shift+ArrowRight".into()
            ),
            ("binding_Fit".into(), "Shift+ArrowUp".into()),
            ("binding_Focus".into(), "Cmd+Shift+ArrowDown".into()),
        ])));
        assert_eq!(
            registry.get(Action::FrameLeft),
            Chord::parse("Shift+ArrowLeft")
        );
        assert_eq!(
            registry.get(Action::NudgeLeftFast),
            Chord::parse("Cmd+Shift+ArrowLeft")
        );
        assert_eq!(
            registry.get(Action::NudgeRightFast),
            Chord::parse("Alt+Shift+ArrowRight")
        );
        assert_eq!(registry.get(Action::FrameTop), None);
        assert_eq!(registry.get(Action::Fit), Chord::parse("Shift+ArrowUp"));
        assert_eq!(registry.get(Action::NudgeDownFast), None);
        assert_eq!(
            registry.get(Action::Focus),
            Chord::parse("Cmd+Shift+ArrowDown")
        );
    }
    #[test]
    fn settings_uses_command_o_and_migrates_the_old_default_pair() {
        let mut registry = Registry::default();
        let modifiers = Mods {
            command: true,
            ..Mods::default()
        };
        assert_eq!(registry.key(Key::O, modifiers), Some(Action::Settings));
        assert!(registry.get(Action::Open).is_none());
        let mut values = registry.preferences();
        values.insert("binding_Settings".into(), "Cmd+Comma".into());
        values.insert("binding_Open".into(), "Cmd+O".into());
        assert!(registry.load(&values));
        assert_eq!(registry.key(Key::O, modifiers), Some(Action::Settings));
        assert!(registry.get(Action::Open).is_none());
        values.insert("binding_Settings".into(), "Alt+S".into());
        assert!(registry.load(&values));
        assert_eq!(registry.key(Key::O, modifiers), Some(Action::Open));
        assert_eq!(registry.get(Action::Settings).unwrap().encode(), "Alt+S");
    }

    #[test]
    fn shortcut_labels_use_symbols_without_changing_persisted_chords() {
        let mut registry = Registry::default();
        for (action, chord, suffix) in [
            (Action::ZoomIn, "Equals", "="),
            (Action::ZoomOut, "Minus", "−"),
            (Action::Settings, "Cmd+Comma", ","),
            (Action::Shortcuts, "Slash", "/"),
        ] {
            registry.set(action, chord);
            assert!(registry.label(action).ends_with(suffix));
            assert_eq!(registry.get(action).unwrap().encode(), chord);
        }
    }
    #[test]
    fn window_actions_rebind_and_survive_settings_roundtrip() {
        let mut registry = Registry::default();
        for (action, chord) in [
            (Action::Pin, "Alt+T"),
            (Action::MoveWindow, "Alt+M"),
            (Action::Fullscreen, "Alt+F11"),
        ] {
            registry.set(action, chord);
        }
        let mut restored = Registry::default();
        assert!(restored.load(&registry.preferences()));
        assert_eq!(restored, registry);
        let alt = Mods {
            alt: true,
            ..Mods::default()
        };
        assert_eq!(restored.key(Key::T, alt), Some(Action::Pin));
        assert_eq!(restored.key(Key::M, alt), Some(Action::MoveWindow));
        assert_eq!(restored.key(Key::F11, alt), Some(Action::Fullscreen));
    }
    #[test]
    fn retired_hand_binding_does_not_restore_a_mode_or_break_pan_gestures() {
        let mut registry = Registry::default();
        let mut preferences = registry.preferences();
        preferences.insert("binding_Hand".into(), "H".into());
        assert!(registry.load(&preferences));
        assert_eq!(registry.key(Key::H, Mods::default()), None);
        assert!(!registry.preferences().contains_key("binding_Hand"));
        assert_eq!(
            registry.pointer(1, Mods::default(), &HashSet::new()),
            Some(Action::MoveDrag)
        );
        assert_eq!(
            registry.pointer(1, Mods::default(), &HashSet::from([Key::Space])),
            Some(Action::PanSpaceDrag)
        );
        assert_eq!(
            registry.pointer(3, Mods::default(), &HashSet::new()),
            Some(Action::PanDrag)
        );
    }
    #[test]
    fn selection_pointer_chords_are_exact_and_respect_custom_bindings() {
        let mut registry = Registry::default();
        let held = HashSet::new();
        let cmd = Mods {
            command: true,
            ..Mods::default()
        };
        let both = Mods { shift: true, ..cmd };
        assert_eq!(registry.pointer(1, cmd, &held), Some(Action::ToggleDrag));
        assert_eq!(registry.pointer(1, both, &held), Some(Action::ToggleDrag));
        assert_eq!(
            registry.pointer(
                1,
                Mods {
                    shift: true,
                    ..Mods::default()
                },
                &held
            ),
            Some(Action::ExtendDrag)
        );
        assert_eq!(registry.pointer(1, Mods { alt: true, ..cmd }, &held), None);
        assert_eq!(registry.pointer(1, cmd, &HashSet::from([Key::Space])), None);
        registry.set(Action::DuplicateDrag, "Cmd+Shift+Mouse1");
        assert_eq!(
            registry.pointer(1, both, &held),
            Some(Action::DuplicateDrag)
        );
        registry.set(Action::ToggleDrag, "");
        assert_eq!(registry.pointer(1, cmd, &held), None);
    }
    #[test]
    fn exact_modifiers_do_not_turn_screenshot_chords_into_other_commands() {
        let registry = Registry::default();
        let cmd = Mods {
            command: true,
            ..Mods::default()
        };
        assert_eq!(registry.key(Key::N, cmd), Some(Action::New));
        assert_eq!(registry.key(Key::N, Mods { alt: true, ..cmd }), None);
        assert_eq!(registry.key(Key::N, Mods { shift: true, ..cmd }), None);
        assert_eq!(registry.key(Key::K, cmd), Some(Action::Palette));
        assert_eq!(
            registry.key(Key::ArrowUp, Mods::default()),
            Some(Action::NudgeUp)
        );
        assert_eq!(registry.key(Key::ArrowUp, cmd), None);
    }
    #[test]
    fn presets_resolve_navigation_ambiguities_and_preview_remaining_conflicts() {
        let mut registry = Registry::default();
        assert!(registry.conflicts().is_empty());
        for action in ACTIONS {
            assert!(
                action.default().is_empty() || registry.get(*action).is_some(),
                "invalid default: {}",
                action.id()
            );
        }
        let pure = registry.preset(true);
        assert!(pure.conflicts().is_empty());
        assert_eq!(
            pure.key(Key::ArrowUp, Mods::default()),
            Some(Action::BringFront)
        );
        assert_eq!(
            pure.pointer(
                1,
                Mods {
                    alt: true,
                    ..Mods::default()
                },
                &HashSet::new()
            ),
            Some(Action::PanAltDrag)
        );
        assert_eq!(pure.key(Key::Space, Mods::default()), Some(Action::Focus));
        assert_eq!(
            pure.pointer(1, Mods::default(), &HashSet::from([Key::Space])),
            Some(Action::PanSpaceDrag)
        );
        let mut overlap = registry.clone();
        overlap.set(Action::PanSpaceDrag, "R+Mouse1");
        assert!(
            overlap
                .conflicts()
                .contains(&(Action::RotateCw, Action::PanSpaceDrag))
        );
        registry.set(Action::Save, "Alt+Mouse1");
        assert!(!registry.preset(true).conflicts().is_empty());
    }
    #[test]
    fn settings_roundtrip_and_reject_corruption_without_partial_changes() {
        let mut registry = Registry::default().preset(true);
        let mut loaded = Registry::default();
        assert!(loaded.load(&registry.preferences()));
        assert_eq!(loaded, registry);
        let original = registry.clone();
        let mut values = registry.preferences();
        values.insert("binding_Save".into(), "Cmd+N".into());
        assert!(!registry.load(&values));
        assert_eq!(registry, original);
        values.insert("binding_Save".into(), "bogus".into());
        assert!(!registry.load(&values));
        for action in ACTIONS {
            if let Some(chord) = original.get(*action) {
                assert_eq!(Chord::parse(&chord.encode()), Some(chord));
            }
        }
    }
}
