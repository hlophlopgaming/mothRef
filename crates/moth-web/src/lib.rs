// SPDX-License-Identifier: GPL-3.0-or-later
//! Browser bindings for the read-only board viewer.
#![forbid(unsafe_code)]

use moth_scene::{Content, NoteKind, Rect};
use serde_json::{Value, json};
use std::io::Cursor;

/// Decodes board metadata in a worker. Images remain ranges into the local file.
#[cfg_attr(target_arch = "wasm32", wasm_bindgen::prelude::wasm_bindgen)]
pub fn read_board(bytes: &[u8]) -> Result<String, String> {
    let board =
        moth_format::board::read(&mut Cursor::new(bytes)).map_err(|error| error.to_string())?;
    if board.scene.len() > 5_000 {
        return Err("This preview supports up to 5,000 board items.".into());
    }
    let mut items: Vec<_> = board.scene.items().collect();
    items.sort_unstable_by(|a, b| (!a.is_group(), &a.z, a.id).cmp(&(!b.is_group(), &b.z, b.id)));

    let items = items.into_iter().map(|item| {
        let rect = item.rect;
        let t = item.transform;
        let envelope = rect.rotated_envelope(t.rotation);
        let [left, top] = envelope.lower();
        let [right, bottom] = envelope.upper();
        let content = match &item.content {
            Content::Image(id) => json!({
                "kind": "image",
                "id": id.to_hex().as_str(),
                "range": board.blobs.get(id).map(|blob| [blob.offset, blob.offset + blob.length]),
                "offset": t.content_offset,
                "scale": t.content_scale,
                "angle": t.content_rotation,
                "grayscale": t.grayscale,
            }),
            Content::PdfPage { index, .. } => json!({
                "kind": "pdf",
                "page": u64::from(*index) + 1,
            }),
            Content::Text(text) => json!({
                "kind": "note",
                "text": text,
                "size": item.note_font_size(),
                "wrap": t.note_wrap,
                "card": t.note_kind != NoteKind::Label,
                "color": t.note_color,
            }),
            Content::Group(group) => json!({
                "kind": "group",
                "title": group.title,
                "color": group.rgb(),
            }),
            Content::Gamut(gamut) => json!({
                "kind": "gamut",
                "colors": gamut.colors,
            }),
            Content::Stroke(_) | Content::ConnectedStroke(_) => {
                let stroke = item.stroke().expect("stroke items always carry a path");
                json!({
                    "kind": "stroke",
                    "points": stroke.points,
                    "width": stroke.world_width(rect),
                    "color": stroke.color,
                })
            }
        };
        json!({
            "name": item.name,
            "rect": frame(rect),
            "bounds": [left, top, right - left, bottom - top],
            "rotation": t.rotation,
            "opacity": t.opacity,
            "flip": t.flip,
            "content": content,
        })
    }).collect::<Vec<Value>>();

    Ok(json!({
        "bounds": board.scene.bounds().map(frame),
        "recovered": board.recovered,
        "items": items,
    })
    .to_string())
}

fn frame(rect: Rect) -> [f32; 4] {
    [rect.x, rect.y, rect.width, rect.height]
}
