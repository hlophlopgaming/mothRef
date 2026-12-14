// SPDX-License-Identifier: GPL-3.0-or-later
//! Shared image-detail planning primitives for board and floating views.
//!
//! Keeping ordering and camera selection here gives every image surface the same
//! policy without coupling it to the renderer or decoder implementation.
use super::*;

/// Until the header is known, request just enough to decide whether tiles take over.
pub(super) fn preview_side(
    pixels: f32,
    original: Option<[u32; 2]>,
    mode: moth_io::CacheMode,
) -> u32 {
    let side = moth_render::preview_side(pixels).min(mode.max_side());
    match original {
        Some([w, h])
            if mode == moth_io::CacheMode::MemoryLowQuality
                || w.max(h) <= mode.tile_threshold() =>
        {
            side
        }
        _ => side.min(moth_io::tiles::SIDE),
    }
}

pub(super) fn request_priority(
    a: &(moth_io::Request, f32, f32),
    b: &(moth_io::Request, f32, f32),
) -> std::cmp::Ordering {
    b.1.total_cmp(&a.1)
        .then_with(|| a.2.total_cmp(&b.2))
        .then(a.0.handle.0.cmp(&b.0.handle.0))
        .then(a.0.tile.cmp(&b.0.tile))
        .then(a.0.side.cmp(&b.0.side))
}

/// Selects the coordinate system used by detail planning.
///
/// Drawing sessions render in their stage space, while board and floating
/// images use the board viewport and camera.
pub(super) fn request_view(
    viewport: egui::Rect,
    camera: Camera,
    stage: Option<egui::Rect>,
    target: Camera,
) -> (egui::Rect, Camera) {
    stage.map_or((viewport, camera), |clip| (clip, target))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn previews_upgrade_after_header_unless_tiles_supply_detail() {
        use moth_io::{CacheMode, tiles::SIDE};
        for mode in CacheMode::ALL {
            assert_eq!(preview_side(1920., None, mode), SIDE);
            let expected = match mode {
                CacheMode::Full => SIDE,
                CacheMode::MemoryLowQuality => mode.max_side(),
                CacheMode::Disk | CacheMode::Memory | CacheMode::NoCache => 2048,
            };
            assert_eq!(preview_side(1920., Some([1080, 1920]), mode), expected);
            let large = if mode == CacheMode::MemoryLowQuality {
                mode.max_side()
            } else {
                SIDE
            };
            assert_eq!(preview_side(1920., Some([4096, 2048]), mode), large);
        }
    }

    #[test]
    fn priority_prefers_area_then_distance_then_stable_identity() {
        let request = |handle| moth_io::Request {
            pdf_page: None,
            tile: None,
            handle: Handle(handle),
            side: 2048,
            format: moth_io::ImageFormat::Rgba8,
            blob: Some(BlobId::from_bytes([1; 32])),
        };
        let mut candidates = [
            (request(1), 10., 0.),
            (request(2), 20., 100.),
            (request(4), 20., 25.),
            (request(3), 20., 25.),
        ];
        candidates.sort_by(request_priority);
        assert_eq!(candidates.map(|entry| entry.0.handle.0), [3, 4, 2, 1]);
    }

    #[test]
    fn stage_uses_stage_coordinates() {
        let board = egui::Rect::from_min_max(egui::pos2(200., 100.), egui::pos2(800., 600.));
        let stage = egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1920., 1080.));
        let camera = Camera {
            zoom: 0.05,
            origin: [5000., 3000.],
        };
        let target = Camera::default();
        let (clip, actual) = request_view(board, camera, Some(stage), target);
        assert_eq!(clip, stage);
        assert_eq!(actual.zoom, target.zoom);
        assert_eq!(actual.origin, target.origin);
    }
}
