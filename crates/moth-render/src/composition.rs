// SPDX-License-Identifier: GPL-3.0-or-later
use super::{BACKDROP, Camera, Instance, Item, LOCAL};

/// Guide quads share the backdrop batch so the next image still paints over them.
pub(super) fn append(
    item: &Item,
    original: [u32; 2],
    camera: Camera,
    screen: [f32; 2],
    scale: f32,
    instances: &mut Vec<Instance>,
    classes: &mut Vec<usize>,
) {
    let t = item.transform;
    let guide = t.composition;
    if !guide.enabled || guide.opacity == 0 || t.opacity == 0. {
        return;
    }
    let rect = item.rect;
    let center = [rect.x + rect.width * 0.5, rect.y + rect.height * 0.5];
    let (sin, cos) = t.rotation.sin_cos();
    let [r, g, b] = guide.color.map(|c| {
        let c = f32::from(c) / 255.;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    });
    let color = [r, g, b, f32::from(guide.opacity) / 100. * t.opacity];
    guide.segments(rect, t, original, |segment| {
        let [a, b] = segment.map(|[x, y]| {
            let x = (x - 0.5) * rect.width;
            let y = (y - 0.5) * rect.height;
            camera.screen([center[0] + x * cos - y * sin, center[1] + x * sin + y * cos])
        });
        let delta = [b[0] - a[0], b[1] - a[1]];
        let length = delta[0].hypot(delta[1]);
        if length <= f32::EPSILON || !length.is_finite() {
            return;
        }
        let normal = [-delta[1] / length / scale, delta[0] / length / scale];
        let size = [length * scale, 2.];
        let normal_in_frame = [
            (normal[0] * cos + normal[1] * sin) / (camera.zoom * rect.width),
            (normal[1] * cos - normal[0] * sin) / (camera.zoom * rect.height),
        ];
        let frame_corners = LOCAL.map(|[x, y]| {
            let [u, v] = segment[x as usize];
            [
                u + normal_in_frame[0] * (2. * y - 1.),
                v + normal_in_frame[1] * (2. * y - 1.),
            ]
        });
        instances.push(Instance {
            corners: LOCAL.map(|[x, y]| {
                [
                    (a[0] + delta[0] * x + normal[0] * (2. * y - 1.)) * 2. / screen[0] - 1.,
                    1. - (a[1] + delta[1] * x + normal[1] * (2. * y - 1.)) * 2. / screen[1],
                ]
            }),
            frame: LOCAL.map(|[x, y]| [x * size[0], y * size[1]]),
            region: color,
            layer: 0,
            lod: -1.,
            // The stroke's thickness is clipped against the rotated image frame.
            appearance: frame_corners.map(|point| point[0]),
            tint: frame_corners.map(|point| point[1]),
        });
        classes.push(BACKDROP);
    });
}
