// SPDX-License-Identifier: GPL-3.0-or-later
//! Real GPU checks and measurements, shared by CI and xtask.
use crate::Registry;
use moth_io::{Decoded, ImageFormat, Mip};
use moth_scene::{Camera, Command, Item, Rect, Scene};
use std::time::{Duration, Instant};
/// A measurement includes GPU completion, rather than only CPU submission time.
pub struct Measurement {
    /// Makes hardware and software rendering distinguishable.
    pub adapter: String,
    /// Includes GPU completion so submission speed cannot hide slow frames.
    pub p99_ms: f64,
    /// Reports allocated GPU pages rather than source image sizes.
    pub texture_bytes: u64,
    /// Records the sample size needed to interpret a percentile.
    pub frames: usize,
}
/// Generates deterministic colored references without relying on external images.
pub fn fixture(index: u32, side: u32) -> Decoded {
    let raw = index.to_le_bytes();
    let color = [raw[0], raw[1], 127, 255];
    let mut rgba = Vec::with_capacity((side * side * 4) as usize);
    for _ in 0..side * side {
        rgba.extend_from_slice(&color);
    }
    let mut mips = vec![Mip {
        width: side,
        height: side,
        bytes: rgba,
    }];
    let mut s = side;
    while s > 1 {
        s /= 2;
        let mut rgba = Vec::with_capacity((s * s * 4) as usize);
        for _ in 0..s * s {
            rgba.extend_from_slice(&color);
        }
        mips.push(Mip {
            width: s,
            height: s,
            bytes: rgba,
        });
    }
    Decoded {
        pdf_page: false,
        tile: None,
        hash: hash_fixture(index),
        original: [side, side],
        mips,
        format: ImageFormat::Rgba8,
    }
}
fn hash_fixture(index: u32) -> moth_scene::BlobId {
    // Content identity is computed by the decoder for the deterministic PNG fixture.
    let mut bytes = [0u8; 32];
    bytes[..4].copy_from_slice(&index.to_le_bytes());
    moth_scene::BlobId::from_bytes(bytes)
}
/// A 100×100 board exercises distinct resident layers and spatial culling.
pub fn board() -> Result<Scene, String> {
    let mut scene = Scene::default();
    for i in 0..10_000u32 {
        let item = Item::image(
            hash_fixture(i),
            Rect {
                x: (i % 100) as f32 * 10.,
                y: (i / 100) as f32 * 10.,
                width: 9.,
                height: 9.,
            },
            scene.top(),
        );
        scene
            .apply(Command::Insert(item))
            .map_err(|e| e.to_string())?;
    }
    Ok(scene)
}
/// GPU objects are owned by one headless session and released together.
pub struct Harness {
    device: wgpu::Device,
    queue: wgpu::Queue,
    registry: Registry,
    target: wgpu::Texture,
    scene: Scene,
    adapter: String,
}
impl Harness {
    /// Adapter failure is an error, never a silently skipped golden test.
    pub async fn new(software: bool) -> Result<Self, String> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let (adapter, device, queue) = crate::request_device(&instance, None, software).await?;
        let mut registry =
            Registry::new(&device, wgpu::TextureFormat::Rgba8Unorm, ImageFormat::Rgba8);
        for i in 0..10_000 {
            registry.upload(&device, &queue, &fixture(i, 16));
        }
        let target = target(&device, 1000, 1000);
        let scene = board()?;
        Ok(Self {
            device,
            queue,
            registry,
            target,
            scene,
            adapter: adapter.get_info().name,
        })
    }
    /// Moves the camera over a loaded board; no disk or decode is involved in panning.
    pub fn frame(&mut self, index: usize) -> Result<Duration, String> {
        let start = Instant::now();
        let camera = Camera {
            origin: [(index % 20) as f32 * 0.1, 0.],
            zoom: 1.,
        };
        let items = self.scene.query(Rect {
            x: camera.origin[0],
            y: 0.,
            width: 1000.,
            height: 1000.,
        });
        let view = self.target.create_view(&Default::default());
        self.registry
            .draw(
                &self.device,
                &self.queue,
                crate::Target {
                    opacity: 1.,
                    grid: None,
                    view: &view,
                    screen: [1000., 1000.],
                    clip: None,
                    clear: wgpu::Color::BLACK,
                },
                &items,
                camera,
            )
            .map_err(|error| error.to_string())?;
        self.device
            .poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: Some(Duration::from_secs(10)),
            })
            .map_err(|e| e.to_string())?;
        Ok(start.elapsed())
    }
    /// Measures a newly uploaded paste through GPU completion on an otherwise blank board.
    pub fn show(&mut self, image: &Decoded) -> Result<(), String> {
        self.scene = Scene::default();
        self.registry.upload(&self.device, &self.queue, image);
        self.scene
            .apply(Command::Insert(Item::image(
                image.hash,
                Rect {
                    x: 0.,
                    y: 0.,
                    width: 600.,
                    height: 600. * image.original[1] as f32 / image.original[0] as f32,
                },
                None,
            )))
            .map_err(|e| e.to_string())?;
        self.frame(0)?;
        Ok(())
    }
    /// Warmup is excluded from the measured distribution.
    pub fn measure(&mut self, frames: usize) -> Result<Measurement, String> {
        for i in 0..10 {
            self.frame(i)?;
        }
        let mut times = Vec::with_capacity(frames);
        for i in 0..frames {
            times.push(self.frame(i)?.as_secs_f64() * 1000.);
        }
        times.sort_by(f64::total_cmp);
        Ok(Measurement {
            adapter: self.adapter.clone(),
            p99_ms: times[((frames * 99) / 100).min(frames - 1)],
            texture_bytes: self.registry.allocated_bytes(),
            frames,
        })
    }
}
fn target(device: &wgpu::Device, width: u32, height: u32) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("headless output"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    })
}
/// Copies a rendered target back to CPU bytes so a golden can compare pixels.
fn readback(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    texture: &wgpu::Texture,
    stride: u32,
) -> Result<Vec<u8>, String> {
    let size = texture.size();
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("golden readback"),
        size: u64::from(stride) * u64::from(size.height),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(stride),
                rows_per_image: Some(size.height),
            },
        },
        wgpu::Extent3d {
            width: size.width,
            height: size.height,
            depth_or_array_layers: 1,
        },
    );
    queue.submit([encoder.finish()]);
    let (tx, rx) = std::sync::mpsc::channel();
    buffer.slice(..).map_async(wgpu::MapMode::Read, move |r| {
        let _ = tx.send(r);
    });
    device
        .poll(wgpu::PollType::Wait {
            submission_index: None,
            timeout: Some(Duration::from_secs(10)),
        })
        .map_err(|e| e.to_string())?;
    rx.recv()
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
    let bytes = buffer
        .slice(..)
        .get_mapped_range()
        .map_err(|e| e.to_string())?
        .to_vec();
    buffer.unmap();
    Ok(bytes)
}
/// A block stripe keeps every sample a few pixels clear of a color boundary.
fn stripe(pixel: u32) -> u8 {
    ((pixel / 8) % 4 * 36) as u8
}
/// Golden for arbitrary rotation, content crop/zoom and mirroring.
///
/// One 32x32 source of 8-pixel stripe blocks is drawn at (16,16) under several transforms.
/// Each sample names the target pixel, the source pixel it must show, and `None` where the
/// frame must clip the content away; the arithmetic behind every pair is in the comments.
pub async fn golden_transform(software: bool) -> Result<(), String> {
    use moth_scene::Transform;
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let (_, device, queue) = crate::request_device(&instance, None, software).await?;
    let mut registry = Registry::new(&device, wgpu::TextureFormat::Rgba8Unorm, ImageFormat::Rgba8);
    let mut image = fixture(0, 32);
    for mip in &mut image.mips {
        for (index, pixel) in mip.bytes.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let (x, y) = (index as u32 % mip.width, index as u32 / mip.width);
            *pixel = [stripe(x), stripe(y), 0, 255];
        }
    }
    registry.upload(&device, &queue, &image);
    let square = Rect {
        x: 16.,
        y: 16.,
        width: 32.,
        height: 32.,
    };
    type Sample = ((u32, u32), Option<(u32, u32)>);
    /// A warm sepia-like tone for the monochrome case.
    const TINT: [f32; 3] = [0.75, 0.55, 0.35];
    let cases: [(&str, Rect, Transform, &[Sample]); 10] = [
        (
            "identity",
            square,
            Transform::default(),
            // At scale 1 the source exactly covers the frame, so world equals source.
            &[((19, 35), Some((4, 20))), ((43, 19), Some((28, 4)))],
        ),
        (
            "canvas grayscale",
            square,
            Transform::default(),
            &[((19, 35), Some((4, 20))), ((43, 19), Some((28, 4)))],
        ),
        (
            "canvas tint",
            square,
            Transform::default(),
            &[((19, 35), Some((4, 20))), ((43, 19), Some((28, 4)))],
        ),
        (
            "half opacity",
            square,
            Transform {
                opacity: 0.5,
                ..Transform::default()
            },
            &[((19, 35), Some((4, 20))), ((43, 19), Some((28, 4)))],
        ),
        (
            "grayscale",
            square,
            Transform {
                grayscale: true,
                ..Transform::default()
            },
            &[((19, 35), Some((4, 20))), ((43, 19), Some((28, 4)))],
        ),
        (
            "content zoom",
            square,
            Transform {
                content_scale: 2.,
                ..Transform::default()
            },
            // Doubling the content shows the middle half: source = (world + 32) / 2.
            &[((19, 35), Some((12, 20))), ((43, 19), Some((20, 12)))],
        ),
        (
            "content flip",
            square,
            Transform {
                content_scale: 2.,
                flip: [true, false],
                ..Transform::default()
            },
            // Mirroring puts source x at 32 minus the unmirrored column.
            &[((19, 35), Some((20, 20))), ((43, 19), Some((8, 8)))],
        ),
        (
            "content rotation",
            square,
            Transform {
                content_scale: 2.,
                content_rotation: std::f32::consts::FRAC_PI_2,
                ..Transform::default()
            },
            // A quarter turn inside the frame maps source x to world y and source y to world -x.
            &[((19, 27), Some((8, 20))), ((43, 35), Some((20, 8)))],
        ),
        (
            "item rotation",
            square,
            Transform {
                rotation: std::f32::consts::FRAC_PI_2,
                ..Transform::default()
            },
            // Turning the whole item keeps the square frame in place and turns the content.
            &[((19, 27), Some((8, 28))), ((43, 35), Some((20, 4)))],
        ),
        (
            "rotated frame clips",
            Rect {
                x: 0.,
                y: 0.,
                width: 64.,
                height: 32.,
            },
            Transform {
                rotation: std::f32::consts::FRAC_PI_4,
                ..Transform::default()
            },
            // 45 degrees leaves the frame's corners empty, so the second sample sits inside
            // the content quad but outside the frame and must be discarded.
            &[((34, 24), Some((20, 20))), ((17, 30), None)],
        ),
    ];
    let texture = target(&device, 64, 64);
    let view = texture.create_view(&Default::default());
    for (name, rect, transform, samples) in cases {
        registry.grayscale = matches!(name, "canvas grayscale" | "canvas tint");
        registry.tint = (name == "canvas tint").then_some(TINT);
        let mut scene = Scene::default();
        let mut item = Item::image(image.hash, rect, None);
        item.transform = transform;
        scene
            .apply(Command::Insert(item))
            .map_err(|e| e.to_string())?;
        let items = scene.query(Rect {
            x: 0.,
            y: 0.,
            width: 64.,
            height: 64.,
        });
        registry
            .draw(
                &device,
                &queue,
                crate::Target {
                    opacity: 1.,
                    grid: None,
                    view: &view,
                    screen: [64., 64.],
                    clip: None,
                    clear: wgpu::Color::BLACK,
                },
                &items,
                Camera::default(),
            )
            .map_err(|error| error.to_string())?;
        let bytes = readback(&device, &queue, &texture, 256)?;
        for &((x, y), source) in samples {
            let expected = match source {
                Some((source_x, source_y)) => [stripe(source_x), stripe(source_y), 0, 255],
                None => [0, 0, 0, 255],
            };
            let mut expected = expected;
            if source.is_some() {
                if transform.grayscale || registry.grayscale {
                    let linear = |value: u8| {
                        let v = value as f32 / 255.;
                        if v <= 0.04045 {
                            v / 12.92
                        } else {
                            ((v + 0.055) / 1.055).powf(2.4)
                        }
                    };
                    let l = linear(expected[0]) * 0.2126
                        + linear(expected[1]) * 0.7152
                        + linear(expected[2]) * 0.0722;
                    let encode = |l: f32| {
                        if l <= 0.0031308 {
                            12.92 * l
                        } else {
                            1.055 * l.powf(1. / 2.4) - 0.055
                        }
                    };
                    if registry.tint.is_some() && !transform.grayscale {
                        // Same lightness mapping as the shader's `monochrome`.
                        let v = l.powf(1. / 2.2);
                        for (channel, tint) in expected[..3].iter_mut().zip(TINT) {
                            let toned = if v > 0.5 {
                                tint + (1. - tint) * (2. * v - 1.)
                            } else {
                                tint * 2. * v
                            };
                            *channel = (encode(toned.powf(2.2)) * 255.).round() as u8;
                        }
                    } else {
                        expected[..3].fill((encode(l) * 255.).round() as u8);
                    }
                }
                for channel in &mut expected[..3] {
                    *channel = (*channel as f32 * transform.opacity).round() as u8;
                }
            }
            let pixel = &bytes[(y as usize * 256 + x as usize * 4)..][..4];
            if pixel.iter().zip(expected).any(|(&a, b)| a.abs_diff(b) > 3) {
                return Err(format!(
                    "{name} mismatch at ({x},{y}): {pixel:?} != {expected:?}"
                ));
            }
        }
    }
    registry.clear();
    if registry.allocated_bytes() != 0 {
        return Err("registry leaked textures".into());
    }
    Ok(())
}
/// Compares every pixel against a two-image overlap golden with channel tolerance.
pub async fn golden(software: bool) -> Result<(), String> {
    golden_view(software, 1., wgpu::Color::BLACK, false).await
}
async fn golden_view(
    software: bool,
    opacity: f32,
    clear: wgpu::Color,
    grid: bool,
) -> Result<(), String> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let (_, device, queue) = crate::request_device(&instance, None, software).await?;
    let mut registry = Registry::new(&device, wgpu::TextureFormat::Rgba8Unorm, ImageFormat::Rgba8);
    let mut scene = Scene::default();
    for (i, color, offset) in [(0, [120, 90, 60, 255], 0.), (1, [0, 0, 255, 255], 16.)] {
        let mut image = fixture(i, 16);
        for mip in &mut image.mips {
            for pixel in mip.bytes.as_chunks_mut::<4>().0 {
                pixel.copy_from_slice(&color);
            }
        }
        registry.upload(&device, &queue, &image);
        scene
            .apply(Command::Insert(Item::image(
                image.hash,
                Rect {
                    x: offset,
                    y: offset,
                    width: 32.,
                    height: 32.,
                },
                scene.top(),
            )))
            .map_err(|e| e.to_string())?;
    }
    // The final green item must survive crossing the instance-batch boundary.
    let backdrop = scene
        .items()
        .min_by(|a, b| a.z.cmp(&b.z))
        .expect("the golden scene contains the two images inserted above")
        .clone();
    for _ in 0..10_000 {
        let mut item = backdrop.clone();
        item.id = moth_scene::Uuid::now_v7();
        scene
            .apply(Command::Insert(item))
            .map_err(|e| e.to_string())?;
    }
    let odd = moth_io::preview_rgba(31, 17, &[0, 255, 0, 255].repeat(31 * 17), 31)
        .map_err(|e| e.to_string())?;
    registry.upload(&device, &queue, &odd);
    scene
        .apply(Command::Insert(Item::image(
            odd.hash,
            Rect {
                x: 48.,
                y: 0.,
                width: 8.,
                height: 8.,
            },
            scene.top(),
        )))
        .map_err(|e| e.to_string())?;
    let texture = target(&device, 64, 64);
    let view = texture.create_view(&Default::default());
    let items = scene.query(Rect {
        x: 0.,
        y: 0.,
        width: 64.,
        height: 64.,
    });
    // Reuse the opacity attachment while panning, then return to the original camera.
    for pan in if grid { &[0][..] } else { &[0, 8, 16, 0][..] } {
        let pan = *pan;
        registry
            .draw(
                &device,
                &queue,
                crate::Target {
                    opacity,
                    grid: grid.then_some(crate::Grid {
                        offset: [0., 0.],
                        spacing: 40.,
                        lines: false,
                        color: [1., 1., 1., 1.],
                        major: 1,
                        minor: 1.,
                        size: 1.,
                    }),
                    view: &view,
                    screen: [64., 64.],
                    clip: None,
                    clear,
                },
                &items,
                Camera {
                    origin: [pan as f32; 2],
                    ..Camera::default()
                },
            )
            .map_err(|error| error.to_string())?;
        let bytes = readback(&device, &queue, &texture, 256)?;
        for y in 0..64 {
            for x in 0..64 {
                let world_x = x + pan;
                let world_y = y + pan;
                let mut expected: [f32; 4] = if (48..56).contains(&world_x) && world_y < 8 {
                    [0., 255., 0., 255.]
                } else if (16..48).contains(&world_x) && (16..48).contains(&world_y) {
                    [0., 0., 255., 255.]
                } else if world_x < 32 && world_y < 32 {
                    [120., 90., 60., 255.]
                } else if grid {
                    // White dots of radius 1 at every 40 px, blended over the clear color.
                    let edge = |v: f32| {
                        let q = (v + 0.5) % 40.;
                        q.min(40. - q)
                    };
                    let distance = edge(x as f32).hypot(edge(y as f32));
                    let t = ((distance - 0.5) / 1.).clamp(0., 1.);
                    let dot = 1. - t * t * (3. - 2. * t);
                    [255. * dot, 255. * dot, 255. * dot, 255. * dot]
                } else {
                    [0.; 4]
                };
                let alpha = expected[3] / 255. * opacity;
                for (channel, background) in expected
                    .iter_mut()
                    .zip([clear.r, clear.g, clear.b, clear.a])
                {
                    *channel = *channel * opacity + background as f32 * 255. * (1. - alpha);
                }
                let expected = expected.map(|v| v.round() as u8);
                let pixel = &bytes[(y * 256 + x * 4)..(y * 256 + x * 4 + 4)];
                if pixel.iter().zip(expected).any(|(&a, b)| a.abs_diff(b) > 2) {
                    return Err(format!(
                        "golden mismatch at ({x},{y}): {pixel:?} != {expected:?}"
                    ));
                }
            }
        }
    }
    registry.clear();
    if registry.allocated_bytes() != 0 {
        return Err("registry leaked textures".into());
    }
    Ok(())
}
/// BC7 is lossy, so a solid-color scene verifies the compressed upload path and
/// GPU decode with a tolerance that absorbs BC7 quantization. Skipped (logged)
/// on adapters that cannot bind BC7, where the RGBA8 golden is the fallback path.
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
pub async fn golden_bc7(software: bool) -> Result<(), String> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let (adapter, device, queue) = crate::request_device(&instance, None, software).await?;
    if crate::pick_image_format(&adapter) != ImageFormat::Bc7 {
        tracing::warn!("adapter lacks BC7 support; skipping the BC7 golden");
        return Ok(());
    }
    let mut registry = Registry::new(&device, wgpu::TextureFormat::Rgba8Unorm, ImageFormat::Bc7);
    let mut scene = Scene::default();
    for (i, color, offset) in [(0, [120, 90, 60, 255], 0.), (1, [0, 0, 255, 255], 16.)] {
        let mut image = fixture(i, 16);
        for mip in &mut image.mips {
            for pixel in mip.bytes.as_chunks_mut::<4>().0 {
                pixel.copy_from_slice(&color);
            }
        }
        let hash = image.hash;
        registry.upload(&device, &queue, &moth_io::to_bc7(image));
        scene
            .apply(Command::Insert(Item::image(
                hash,
                Rect {
                    x: offset,
                    y: offset,
                    width: 32.,
                    height: 32.,
                },
                scene.top(),
            )))
            .map_err(|e| e.to_string())?;
    }
    let texture = target(&device, 64, 64);
    let view = texture.create_view(&Default::default());
    let items = scene.query(Rect {
        x: 0.,
        y: 0.,
        width: 64.,
        height: 64.,
    });
    registry
        .draw(
            &device,
            &queue,
            crate::Target {
                opacity: 1.,
                grid: None,
                view: &view,
                screen: [64., 64.],
                clip: None,
                clear: wgpu::Color::BLACK,
            },
            &items,
            Camera::default(),
        )
        .map_err(|error| error.to_string())?;
    let bytes = readback(&device, &queue, &texture, 256)?;
    for y in 0..64 {
        for x in 0..64 {
            let expected: [i32; 3] = if (16..48).contains(&x) && (16..48).contains(&y) {
                [0, 0, 255]
            } else if x < 32 && y < 32 {
                [120, 90, 60]
            } else {
                [0, 0, 0]
            };
            let pixel = &bytes[(y * 256 + x * 4)..][..4];
            if pixel
                .iter()
                .take(3)
                .zip(expected)
                .any(|(&a, b)| (a as i32 - b).abs() > 8)
            {
                return Err(format!(
                    "BC7 golden mismatch at ({x},{y}): {pixel:?} != {expected:?}"
                ));
            }
        }
    }
    registry.clear();
    if registry.allocated_bytes() != 0 {
        return Err("registry leaked textures".into());
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    /// Every test here opens its own GPU device. Mesa's software Vulkan
    /// driver (lavapipe, used on Linux CI) occasionally crashes the test
    /// process with SIGSEGV when several devices are created and torn down
    /// on parallel test threads, so the tests take turns.
    fn gpu() -> std::sync::MutexGuard<'static, ()> {
        static GPU: std::sync::Mutex<()> = std::sync::Mutex::new(());
        GPU.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }
    #[test]
    fn rounded_window_masks_all_four_corners_after_ui() {
        let _gpu = gpu();
        use super::*;
        pollster::block_on(async {
            let instance =
                wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
            let (_, device, queue) = crate::request_device(&instance, None, false).await.unwrap();
            let registry =
                Registry::new(&device, wgpu::TextureFormat::Rgba8Unorm, ImageFormat::Rgba8);
            let texture = target(&device, 64, 40);
            let view = texture.create_view(&Default::default());
            let mut encoder = device.create_command_encoder(&Default::default());
            {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &view,
                        resolve_target: None,
                        depth_slice: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::WHITE),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    ..Default::default()
                });
                registry.clip_window_corners(&mut pass, &queue, [64, 40], 14.);
            }
            queue.submit([encoder.finish()]);
            let pixels = readback(&device, &queue, &texture, 256).unwrap();
            for y in 0usize..40 {
                for x in 0usize..64 {
                    let dx = (13.5_f32 - x.min(63 - x) as f32).max(0.);
                    let dy = (13.5_f32 - y.min(39 - y) as f32).max(0.);
                    let expected = ((14.5 - dx.hypot(dy)).clamp(0., 1.) * 255.).round() as u8;
                    let i = y * 256 + x * 4;
                    assert!(
                        pixels[i..i + 4].iter().all(|v| v.abs_diff(expected) <= 2),
                        "pixel {x},{y}"
                    );
                }
            }
        });
    }

    #[test]
    fn pdf_pages_with_one_original_draw_distinct_pixels() {
        let _gpu = gpu();
        use super::*;
        pollster::block_on(async {
            let instance =
                wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
            let (_, device, queue) = crate::request_device(&instance, None, false).await.unwrap();
            let mut registry =
                Registry::new(&device, wgpu::TextureFormat::Rgba8Unorm, ImageFormat::Rgba8);
            let document = fixture(5, 32).hash;
            let left = Item::pdf_page(
                document,
                0,
                Rect {
                    x: 0.,
                    y: 0.,
                    width: 32.,
                    height: 32.,
                },
                None,
            );
            let right = Item::pdf_page(
                document,
                1,
                Rect {
                    x: 32.,
                    ..left.rect
                },
                Some(&left.z),
            );
            for (item, color) in [(&left, 255), (&right, 255 << 8)] {
                let mut image = fixture(color, 32);
                image.hash = item.render_key().unwrap();
                image.pdf_page = true;
                registry.upload(&device, &queue, &image);
            }
            let texture = target(&device, 64, 64);
            let view = texture.create_view(&Default::default());
            registry
                .draw(
                    &device,
                    &queue,
                    crate::Target {
                        view: &view,
                        screen: [64.; 2],
                        clip: None,
                        clear: wgpu::Color::BLACK,
                        grid: None,
                        opacity: 1.,
                    },
                    &[&left, &right],
                    Camera::default(),
                )
                .unwrap();
            let pixels = readback(&device, &queue, &texture, 256).unwrap();
            let left_pixel = &pixels[16 * 256 + 16 * 4..][..4];
            let right_pixel = &pixels[16 * 256 + 48 * 4..][..4];
            assert!(left_pixel[0] >= 247 && left_pixel[1] <= 8);
            assert!(right_pixel[0] <= 8 && right_pixel[1] >= 247);
        });
    }

    #[test]
    fn tile_detail_fits_the_page_budget_and_recovers_when_the_ceiling_rises() {
        let _gpu = gpu();
        use super::*;
        pollster::block_on(async {
            let instance =
                wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
            let (_, device, queue) = crate::request_device(&instance, None, false).await.unwrap();
            let mut registry =
                Registry::new(&device, wgpu::TextureFormat::Rgba8Unorm, ImageFormat::Rgba8);
            registry.adapt_budget(true, crate::MIN_TEXTURE_BUDGET);
            let mut preview = fixture(57, 256);
            preview.original = [4096; 2];
            registry.upload(&device, &queue, &preview);
            let item = Item::image(
                preview.hash,
                Rect {
                    x: 0.,
                    y: 0.,
                    width: 4096.,
                    height: 4096.,
                },
                None,
            );
            let camera = Camera::default();
            let screen = [3840., 2160.];
            let clip = [0., 0., screen[0], screen[1]];
            registry.fit_tile_budget(&[&item], [camera; 2], screen, clip, 1.);
            let tiles = registry.visible_tiles(&item, camera, screen, clip, 1.);
            assert!(!tiles.is_empty());
            assert!(
                tiles.iter().all(|t| t.level == 1),
                "32 MiB coarsens a 4K viewport instead of thrashing"
            );
            // Tiles fill single-level pages; the preview keeps its mipped page.
            let count = tiles.len() as u32;
            let bytes = crate::array_bytes(256, count.div_ceil(32) * 32, 1, ImageFormat::Rgba8)
                + crate::array_bytes(256, 32, 9, ImageFormat::Rgba8)
                + crate::array_bytes(32, 256, 6, ImageFormat::Rgba8);
            assert!(
                bytes <= crate::MIN_TEXTURE_BUDGET,
                "whole-page allocation and fallback must fit"
            );
            registry.adapt_budget(true, crate::MAX_TEXTURE_BUDGET);
            registry.fit_tile_budget(&[&item], [camera; 2], screen, clip, 1.);
            assert!(
                registry
                    .visible_tiles(&item, camera, screen, clip, 1.)
                    .iter()
                    .all(|t| t.level == 0),
                "raising the ceiling restores original resolution"
            );
        });
    }
    #[test]
    fn a_full_size_class_replaces_one_layer_without_downgrading_neighbors() {
        let _gpu = gpu();
        use super::*;
        pollster::block_on(async {
            let instance =
                wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
            let (_, device, queue) = crate::request_device(&instance, None, false).await.unwrap();
            let mut registry =
                Registry::new(&device, wgpu::TextureFormat::Rgba8Unorm, ImageFormat::Rgba8);
            for index in 0..32 {
                registry.upload(&device, &queue, &fixture(index, 256));
            }
            let bytes = registry.image_bytes();
            registry.adapt_budget(true, bytes);
            registry.upload(&device, &queue, &fixture(999, 256));
            assert_eq!(registry.image_bytes(), bytes);
            assert!(registry.resident(fixture(999, 16).hash, 256));
            assert!(
                registry.resident(fixture(0, 16).hash, 1),
                "the replaced layer retains its fallback"
            );
            for index in 1..32 {
                assert!(
                    registry.resident(fixture(index, 16).hash, 256),
                    "neighbor {index} must keep its detail"
                );
            }
        });
    }
    #[test]
    fn missing_tiles_preserve_the_whole_preview_across_cell_boundaries() {
        let _gpu = gpu();
        use super::*;
        pollster::block_on(async {
            let instance =
                wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
            let (adapter, device, queue) =
                crate::request_device(&instance, None, false).await.unwrap();
            let mut registry =
                Registry::new(&device, wgpu::TextureFormat::Rgba8Unorm, ImageFormat::Rgba8);
            let mut preview = fixture(56, 256);
            preview.original = [4097, 1025];
            for mip in &mut preview.mips {
                mip.height = (mip.width / 4).max(1);
                mip.bytes.truncate((mip.width * mip.height * 4) as usize);
                for (i, pixel) in mip.bytes.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                    pixel.copy_from_slice(if i % 2 == 0 {
                        &[255, 0, 0, 128]
                    } else {
                        &[0, 0, 255, 128]
                    });
                }
            }
            registry.upload(&device, &queue, &preview);
            let item = Item::image(
                preview.hash,
                Rect {
                    x: 0.,
                    y: 0.,
                    width: 4097.,
                    height: 1025.,
                },
                None,
            );
            let camera = Camera {
                origin: [1500., 500.],
                zoom: 1.,
            };
            let texture = target(&device, 256, 256);
            let view = texture.create_view(&Default::default());
            let output = crate::Target {
                view: &view,
                screen: [256.; 2],
                clip: None,
                clear: wgpu::Color::TRANSPARENT,
                grid: None,
                opacity: 1.,
            };
            registry.tile_detail = false;
            registry
                .draw(&device, &queue, output, &[&item], camera)
                .unwrap();
            let whole = readback(&device, &queue, &texture, 1024).unwrap();
            registry.tile_detail = true;
            registry
                .draw(&device, &queue, output, &[&item], camera)
                .unwrap();
            let pieces = readback(&device, &queue, &texture, 1024).unwrap();
            let delta = whole
                .iter()
                .zip(pieces)
                .map(|(&a, b)| a.abs_diff(b))
                .max()
                .unwrap_or(0);
            assert!(
                delta <= 1,
                "fallback cells must sample the same continuous source region: max delta {delta}, adapter {:?}",
                adapter.get_info()
            );
        });
    }
    #[test]
    fn tiled_detail_replaces_preview_without_double_blending_and_frees_on_zoom_out() {
        let _gpu = gpu();
        use super::*;
        pollster::block_on(async {
            let instance =
                wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
            let (adapter, device, queue) =
                crate::request_device(&instance, None, false).await.unwrap();
            for format in [ImageFormat::Rgba8, crate::pick_image_format(&adapter)] {
                let mut registry = Registry::new(&device, wgpu::TextureFormat::Rgba8Unorm, format);
                let mut preview = fixture(55, 256);
                preview.original = [4096, 4096];
                for mip in &mut preview.mips {
                    for pixel in mip.bytes.as_chunks_mut::<4>().0 {
                        pixel.copy_from_slice(&[255, 0, 0, 128]);
                    }
                }
                #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
                if format == ImageFormat::Bc7 {
                    preview = moth_io::to_bc7(preview);
                }
                registry.upload(&device, &queue, &preview);
                let mut item = Item::image(
                    preview.hash,
                    Rect {
                        x: 0.,
                        y: 0.,
                        width: 4096.,
                        height: 4096.,
                    },
                    None,
                );
                item.transform.opacity = 0.5;
                let camera = Camera {
                    origin: [1500., 1500.],
                    zoom: 1.,
                };
                let visible =
                    registry.visible_tiles(&item, camera, [256., 256.], [0., 0., 256., 256.], 1.);
                assert!(
                    visible.len() <= 9,
                    "tile coverage follows screen pixels, not source size"
                );
                assert!(visible.iter().all(|tile| tile.level == 0));
                let mut keys = std::collections::HashSet::new();
                let mut resident_tiles = visible.clone();
                resident_tiles
                    .extend((0..6).flat_map(|y| {
                        (0..8).map(move |x| moth_io::tiles::Tile { level: 0, x, y })
                    }));
                resident_tiles.sort();
                resident_tiles.dedup();
                for tile in &resident_tiles {
                    let mut detail = fixture(55, 256);
                    detail.original = preview.original;
                    detail.tile = Some(*tile);
                    detail.mips.truncate(1);
                    for pixel in detail.mips[0].bytes.as_chunks_mut::<4>().0 {
                        pixel.copy_from_slice(&[0, 0, 255, 128]);
                    }
                    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
                    if format == ImageFormat::Bc7 {
                        detail = moth_io::to_bc7(detail);
                    }
                    registry.upload(&device, &queue, &detail);
                    keys.insert(tile.key(preview.hash));
                }
                let texture = target(&device, 256, 256);
                let view = texture.create_view(&Default::default());
                let output = crate::Target {
                    view: &view,
                    screen: [256., 256.],
                    clip: None,
                    clear: wgpu::Color::TRANSPARENT,
                    grid: None,
                    opacity: 1.,
                };
                for flip in [false, true] {
                    item.transform.flip = [flip, flip];
                    // The mirrored viewport needs the symmetric tiles, without changing their source identity.
                    let camera = if flip {
                        Camera {
                            origin: [4096. - 1756.; 2],
                            zoom: 1.,
                        }
                    } else {
                        camera
                    };
                    registry
                        .draw(&device, &queue, output, &[&item], camera)
                        .unwrap();
                    let pixels = readback(&device, &queue, &texture, 1024).unwrap();
                    for pixel in pixels.as_chunks::<4>().0 {
                        assert!(
                            pixel
                                .iter()
                                .zip([0u8, 0, 64, 64])
                                .all(|(&a, b)| a.abs_diff(b) <= 3),
                            "{format:?} {pixel:?}"
                        );
                    }
                }
                assert!(keys.iter().all(|key| registry.resident(*key, 256)));
                let before = registry.image_bytes();
                registry.retain_tiles(&std::collections::HashSet::new());
                assert!(
                    registry.image_bytes() < before,
                    "empty tile pages must release actual texture allocation"
                );
                assert!(keys.iter().all(|key| !registry.resident(*key, 1)));
                assert!(registry.resident(preview.hash, 1));
                registry.clear();
                assert_eq!(registry.allocated_bytes(), 0);
            }
        });
    }
    #[test]
    fn zoom_out_copies_resident_mips_and_releases_pages() {
        let _gpu = gpu();
        use super::*;
        pollster::block_on(async {
            let instance =
                wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
            let (adapter, device, queue) =
                crate::request_device(&instance, None, false).await.unwrap();
            for format in [ImageFormat::Rgba8, crate::pick_image_format(&adapter)] {
                let mut registry = Registry::new(&device, wgpu::TextureFormat::Rgba8Unorm, format);
                let mut image = fixture(42, 1024);
                for (level, mip) in image.mips.iter_mut().enumerate() {
                    for pixel in mip.bytes.as_chunks_mut::<4>().0 {
                        pixel.copy_from_slice(if level == 0 {
                            &[255, 0, 0, 255]
                        } else {
                            &[0, 0, 255, 255]
                        });
                    }
                }
                #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
                if format == ImageFormat::Bc7 {
                    image = moth_io::to_bc7(image);
                }
                registry.upload(&device, &queue, &image);
                let before = registry.image_bytes();
                let small = Item::image(
                    image.hash,
                    Rect {
                        x: 0.,
                        y: 0.,
                        width: 32.,
                        height: 32.,
                    },
                    None,
                );
                let large = Item::image(
                    image.hash,
                    Rect {
                        x: 0.,
                        y: 0.,
                        width: 1024.,
                        height: 1024.,
                    },
                    None,
                );
                let texture = target(&device, 64, 64);
                let view = texture.create_view(&Default::default());
                let output = crate::Target {
                    view: &view,
                    screen: [64., 64.],
                    clip: None,
                    clear: wgpu::Color::BLACK,
                    grid: None,
                    opacity: 1.,
                };
                registry.set_detail_lod(image.hash, 5.);
                registry
                    .draw(
                        &device,
                        &queue,
                        output,
                        &[&small, &large],
                        Camera::default(),
                    )
                    .unwrap();
                assert!(
                    registry.resident(image.hash, 1024),
                    "shared images keep the largest visible demand"
                );

                registry
                    .draw(&device, &queue, output, &[&small], Camera::default())
                    .unwrap();
                assert!(registry.image_bytes() < before);
                assert!(registry.resident(image.hash, 64));
                assert!(!registry.resident(image.hash, 128));
                let pixels = readback(&device, &queue, &texture, 256).unwrap();
                for y in 1..31 {
                    for x in 1..31 {
                        let offset = y * 256 + x * 4;
                        assert!(
                            pixels[offset..offset + 4]
                                .iter()
                                .zip([0u8, 0, 255, 255])
                                .all(|(&a, b)| a.abs_diff(b) <= 8),
                            "{format:?} ({x},{y}): {:?}",
                            &pixels[offset..offset + 4]
                        );
                    }
                }
                let bytes = registry.image_bytes();
                registry
                    .draw(&device, &queue, output, &[&small], Camera::default())
                    .unwrap();
                assert_eq!(registry.image_bytes(), bytes);
                registry.upload(&device, &queue, &image);
                assert!(
                    registry.resident(image.hash, 1024),
                    "zoom-in can restore full detail"
                );
                registry.clear();
                assert_eq!(registry.image_bytes(), 0);
            }
        });
    }
    #[test]
    fn zoom_cycle_releases_the_superseded_small_preview() {
        let _gpu = gpu();
        use super::*;
        pollster::block_on(async {
            let instance =
                wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
            let (_, device, queue) = crate::request_device(&instance, None, false).await.unwrap();
            let mut registry =
                Registry::new(&device, wgpu::TextureFormat::Rgba8Unorm, ImageFormat::Rgba8);
            let detail = fixture(43, 512);
            let mut tiny = fixture(43, 16);
            tiny.original = detail.original;
            let item = Item::image(
                detail.hash,
                Rect {
                    x: 0.,
                    y: 0.,
                    width: 512.,
                    height: 512.,
                },
                None,
            );
            let texture = target(&device, 64, 64);
            let view = texture.create_view(&Default::default());
            let output = crate::Target {
                view: &view,
                screen: [64.; 2],
                clip: None,
                clear: wgpu::Color::BLACK,
                grid: None,
                opacity: 1.,
            };
            let small_camera = Camera {
                zoom: 1. / 32.,
                ..Camera::default()
            };

            registry.upload(&device, &queue, &tiny);
            registry
                .draw(&device, &queue, output, &[&item], small_camera)
                .unwrap();
            registry.upload(&device, &queue, &detail);
            assert!(registry.resident(detail.hash, 512));
            registry.retain_tiles(&Default::default());
            registry
                .draw(&device, &queue, output, &[&item], small_camera)
                .unwrap();

            assert_eq!(registry.preview_detail(detail.hash).unwrap().0, 32.);
            let mut fallback = fixture(43, 32);
            fallback.original = detail.original;
            let mut reference =
                Registry::new(&device, wgpu::TextureFormat::Rgba8Unorm, ImageFormat::Rgba8);
            reference.upload(&device, &queue, &fallback);
            assert_eq!(registry.image_bytes(), reference.image_bytes());
        });
    }

    #[test]
    fn nearest_and_smooth_instances_share_a_texture_without_mixing_pixels() {
        sampling_matches_image_settings(false);
    }

    #[test]
    fn animated_frames_follow_image_smoothing() {
        sampling_matches_image_settings(true);
    }

    fn sampling_matches_image_settings(animated: bool) {
        let _gpu = gpu();
        use super::*;
        use moth_scene::Sampling;
        pollster::block_on(async {
            let instance =
                wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
            let (adapter, device, queue) =
                crate::request_device(&instance, None, false).await.unwrap();
            let format = if animated {
                crate::pick_image_format(&adapter)
            } else {
                ImageFormat::Rgba8
            };
            let mut registry = Registry::new(&device, wgpu::TextureFormat::Rgba8Unorm, format);
            registry.keep_all = true;
            registry.tile_detail = animated;
            let image = Decoded {
                pdf_page: false,
                hash: hash_fixture(1234),
                original: [3, 1],
                tile: None,
                format: ImageFormat::Rgba8,
                mips: vec![Mip {
                    width: 3,
                    height: 1,
                    bytes: vec![255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255],
                }],
            };
            if animated {
                assert!(registry.upload_animation(&device, &queue, &image));
            } else {
                registry.upload(&device, &queue, &image);
            }
            let mut sharp = Item::image(
                image.hash,
                Rect {
                    x: 0.,
                    y: 0.,
                    width: 30.,
                    height: 10.,
                },
                None,
            );
            let mut smooth = Item::image(
                image.hash,
                Rect {
                    x: 30.,
                    ..sharp.rect
                },
                None,
            );
            smooth.transform.sampling = Sampling::Smooth;
            let texture = target(&device, 64, 10);
            let view = texture.create_view(&Default::default());
            let allocated = registry.allocated_bytes();
            for (item_sampling, default) in [
                (Sampling::Nearest, Sampling::Smooth),
                (Sampling::Default, Sampling::Nearest),
                (Sampling::Automatic, Sampling::Smooth),
            ] {
                sharp.transform.sampling = item_sampling;
                registry.sampling = default;
                for flipped in [false, true] {
                    sharp.transform.flip[0] = flipped;
                    registry
                        .draw(
                            &device,
                            &queue,
                            crate::Target {
                                view: &view,
                                screen: [64., 10.],
                                clip: None,
                                clear: wgpu::Color::BLACK,
                                grid: None,
                                opacity: 1.,
                            },
                            &[&sharp, &smooth],
                            Camera::default(),
                        )
                        .unwrap();
                    let pixels = readback(&device, &queue, &texture, 256).unwrap();
                    for x in 0..30 {
                        let offset = 5 * 256 + x * 4;
                        let source = if flipped { (29 - x) / 10 } else { x / 10 };
                        let mut expected = [0u8, 0, 0, 255];
                        expected[source] = 255;
                        assert!(
                            pixels[offset..offset + 4]
                                .iter()
                                .zip(expected)
                                .all(|(&actual, expected)| actual.abs_diff(expected) <= 2)
                        );
                    }
                    let center = 5 * 256 + 37 * 4;
                    assert!(
                        pixels[center] > 100 && pixels[center + 1] > 100,
                        "smooth neighbor must keep interpolation"
                    );
                    assert_eq!(registry.allocated_bytes(), allocated);
                }
            }
            registry.clear();
            assert_eq!(registry.image_bytes(), 0);
        });
    }
    #[test]
    fn detail_refinement_blends_mips_without_extra_textures_or_geometry_changes() {
        let _gpu = gpu();
        use super::*;
        pollster::block_on(async {
            let instance =
                wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
            let (_, device, queue) = crate::request_device(&instance, None, false).await.unwrap();
            let mut registry =
                Registry::new(&device, wgpu::TextureFormat::Rgba8Unorm, ImageFormat::Rgba8);
            let mut image = fixture(42, 128);
            for (level, mip) in image.mips.iter_mut().enumerate() {
                for pixel in mip.bytes.as_chunks_mut::<4>().0 {
                    pixel.copy_from_slice(if level == 0 {
                        &[255, 0, 0, 255]
                    } else {
                        &[0, 0, 255, 255]
                    });
                }
            }
            registry.upload(&device, &queue, &image);
            let allocated = registry.allocated_bytes();
            let item = Item::image(
                image.hash,
                Rect {
                    x: 0.,
                    y: 0.,
                    width: 128.,
                    height: 128.,
                },
                None,
            );
            let texture = target(&device, 32, 32);
            let view = texture.create_view(&Default::default());
            for (level, expected) in [
                (2., [0u8, 0, 255, 255]),
                (0.5, [188, 0, 188, 255]),
                (0., [255, 0, 0, 255]),
            ] {
                assert!(registry.set_detail_lod(image.hash, level));
                assert_eq!(
                    registry.preview_detail(image.hash),
                    Some((128., 128. / level.exp2()))
                );
                registry
                    .draw(
                        &device,
                        &queue,
                        crate::Target {
                            view: &view,
                            screen: [32., 32.],
                            clip: None,
                            clear: wgpu::Color::BLACK,
                            grid: None,
                            opacity: 1.,
                        },
                        &[&item],
                        Camera::default(),
                    )
                    .unwrap();
                let pixels = readback(&device, &queue, &texture, 256).unwrap();
                for y in 1..31 {
                    for x in 1..31 {
                        let offset = y * 256 + x * 4;
                        assert!(
                            pixels[offset..offset + 4]
                                .iter()
                                .zip(expected)
                                .all(|(&actual, expected)| actual.abs_diff(expected) <= 3),
                            "mip {level}: {:?}",
                            &pixels[offset..offset + 4]
                        );
                    }
                }
                assert_eq!(registry.allocated_bytes(), allocated);
            }
            registry.clear();
            assert!(!registry.set_detail_lod(image.hash, 2.));
        });
    }
    #[test]
    fn adaptive_budget_grows_with_pages_and_shrinks_under_memory_pressure() {
        let _gpu = gpu();
        use super::*;
        pollster::block_on(async {
            let instance =
                wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
            let (_, device, queue) = crate::request_device(&instance, None, false).await.unwrap();
            let mut registry =
                Registry::new(&device, wgpu::TextureFormat::Rgba8Unorm, ImageFormat::Rgba8);
            registry.adapt_budget(true, crate::MAX_TEXTURE_BUDGET);
            assert_eq!(registry.budget_bytes(), crate::MIN_TEXTURE_BUDGET);
            assert_eq!(
                registry.allocated_bytes(),
                0,
                "growth must not preallocate textures"
            );
            for index in 0..8 {
                registry.upload(&device, &queue, &fixture(index, 2048));
            }
            let before = registry.allocated_bytes();
            assert!(before > crate::TEXTURE_BUDGET);
            assert!(before <= registry.budget_bytes());
            registry.adapt_budget(true, crate::MIN_TEXTURE_BUDGET);
            assert_eq!(registry.budget_bytes(), crate::MIN_TEXTURE_BUDGET);
            assert!(registry.allocated_bytes() <= registry.budget_bytes());
            assert!(registry.allocated_bytes() < before);
            registry.adapt_budget(true, 1024);
            registry.upload(&device, &queue, &fixture(9, 16));
            assert_eq!(registry.budget_bytes(), 1024);
            assert_eq!(
                registry.image_bytes(),
                0,
                "a page must fit even under extreme pressure"
            );
            registry.adapt_budget(false, crate::MAX_TEXTURE_BUDGET);
            assert_eq!(registry.allocated_bytes(), 0);
            assert_eq!(registry.budget_bytes(), 0);
            for index in 0..8 {
                assert!(!registry.resident(fixture(index, 16).hash, 1));
            }
        });
    }
    #[test]
    fn zoom_detail_upgrades_never_blank_other_resident_images() {
        let _gpu = gpu();
        use super::*;
        pollster::block_on(async {
            let instance =
                wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
            let (_, device, queue) = crate::request_device(&instance, None, false).await.unwrap();
            let mut registry =
                Registry::new(&device, wgpu::TextureFormat::Rgba8Unorm, ImageFormat::Rgba8);
            let mut scene = Scene::default();
            for index in 0..8 {
                let mut image = fixture(64 + index, 256);
                image.original = [2048, 2048];
                registry.upload(&device, &queue, &image);
                scene
                    .apply(Command::Insert(Item::image(
                        image.hash,
                        Rect {
                            x: (index % 4) as f32 * 8.,
                            y: (index / 4) as f32 * 8.,
                            width: 8.,
                            height: 8.,
                        },
                        scene.top(),
                    )))
                    .unwrap();
            }
            let texture = target(&device, 32, 16);
            let view = texture.create_view(&Default::default());
            for upgraded in 0..8 {
                registry.upload(&device, &queue, &fixture(64 + upgraded, 2048));
                let items: Vec<_> = scene.items().collect();
                registry
                    .draw(
                        &device,
                        &queue,
                        crate::Target {
                            opacity: 1.,
                            grid: None,
                            view: &view,
                            screen: [32., 16.],
                            clip: None,
                            clear: wgpu::Color::BLACK,
                        },
                        &items,
                        Camera::default(),
                    )
                    .unwrap();
                let pixels = readback(&device, &queue, &texture, 256).unwrap();
                for index in 0..8 {
                    let offset = (index / 4 * 8 + 4) * 256 + (index % 4 * 8 + 4) * 4;
                    let pixel = &pixels[offset..offset + 4];
                    let expected = [64 + index as u8, 0, 127, 255];
                    assert!(
                        pixel.iter().zip(expected).all(|(&a, b)| a.abs_diff(b) <= 3),
                        "image {index} disappeared while upgrading image {upgraded}: {pixel:?}"
                    );
                }
                assert!(registry.allocated_bytes() <= crate::TEXTURE_BUDGET);
            }
            // A delayed, smaller decode from an earlier zoom must not downgrade detail.
            registry.upload(&device, &queue, &fixture(71, 256));
            assert!(registry.resident(fixture(71, 16).hash, 2048));
            registry.clear();
            assert_eq!(registry.allocated_bytes(), 0);
        });
    }
    #[test]
    fn gif_frames_replace_the_same_texture_without_changing_the_original() {
        let _gpu = gpu();
        use super::*;
        pollster::block_on(async {
            let instance =
                wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
            let (_, device, queue) = crate::request_device(&instance, None, false).await.unwrap();
            let mut registry =
                Registry::new(&device, wgpu::TextureFormat::Rgba8Unorm, ImageFormat::Rgba8);
            let original = fixture(40, 16);
            registry.upload(&device, &queue, &original);
            let key = fixture(100, 16).hash;
            let left = Item::image(
                original.hash,
                Rect {
                    x: 0.,
                    y: 0.,
                    width: 16.,
                    height: 16.,
                },
                None,
            );
            let right = Item::image(
                key,
                Rect {
                    x: 16.,
                    y: 0.,
                    width: 4096.,
                    height: 4096.,
                },
                Some(&left.z),
            );
            registry.tile_detail = true;
            let texture = target(&device, 32, 16);
            let view = texture.create_view(&Default::default());
            let allocated = registry.allocated_bytes();
            for color in [100, 200] {
                let mut frame = fixture(20, 16);
                frame.mips[1] = fixture(color, 8).mips.remove(0);
                frame.hash = key;
                frame.original = [4096, 4096];
                assert!(registry.upload_animation(&device, &queue, &frame));
                assert!(registry.set_detail_lod(key, 1.));
                registry
                    .draw(
                        &device,
                        &queue,
                        crate::Target {
                            opacity: 1.,
                            grid: None,
                            view: &view,
                            screen: [32., 16.],
                            clip: None,
                            clear: wgpu::Color::BLACK,
                        },
                        &[&left, &right],
                        Camera::default(),
                    )
                    .unwrap();
                let pixels = readback(&device, &queue, &texture, 256).unwrap();
                for (x, red) in [(8, 40), (24, color as u8)] {
                    let offset = 8 * 256 + x * 4;
                    assert!(
                        pixels[offset..offset + 4]
                            .iter()
                            .zip([red, 0, 127, 255])
                            .all(|(&a, b)| a.abs_diff(b) <= 3)
                    );
                }
                assert_eq!(registry.allocated_bytes(), allocated);
            }
            registry.release_animation(key);
            assert!(!registry.resident(key, 1));
            assert!(registry.resident(original.hash, 16));
        });
    }

    #[test]
    fn custom_group_rgb_golden() {
        let _gpu = gpu();
        use super::{Camera, ImageFormat, Item, Rect, Registry, readback, target};
        // Metal has no software adapter; Linux CI explicitly checks that path.
        let software = std::env::var_os("MOTHREF_TEST_SOFTWARE").is_some();
        pollster::block_on(async {
            let instance =
                wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
            let (_, device, queue) = crate::request_device(&instance, None, software)
                .await
                .unwrap();
            let mut registry =
                Registry::new(&device, wgpu::TextureFormat::Rgba8Unorm, ImageFormat::Rgba8);
            registry.backdrops[0].fill[3] = 1.;
            let texture = target(&device, 64, 64);
            let view = texture.create_view(&Default::default());
            for rgb in [[0, 0, 0], [255, 255, 255], [12, 128, 240]] {
                let group = Item::group(
                    moth_scene::Group {
                        title: String::new(),
                        color: moth_scene::Group::custom_color(rgb),
                    },
                    Rect {
                        x: 8.,
                        y: 8.,
                        width: 48.,
                        height: 48.,
                    },
                    Default::default(),
                );
                registry
                    .draw(
                        &device,
                        &queue,
                        crate::Target {
                            opacity: 1.,
                            grid: None,
                            view: &view,
                            screen: [64., 64.],
                            clip: None,
                            clear: wgpu::Color::BLACK,
                        },
                        &[&group],
                        Camera::default(),
                    )
                    .unwrap();
                let bytes = readback(&device, &queue, &texture, 256).unwrap();
                for y in 24..40 {
                    for x in 24..40 {
                        let pixel = &bytes[y * 256 + x * 4..][..4];
                        assert!(
                            pixel
                                .iter()
                                .zip([rgb[0], rgb[1], rgb[2], 255])
                                .all(|(a, b)| a.abs_diff(b) <= 2),
                            "{pixel:?} != {rgb:?}"
                        );
                    }
                }
            }
        });
    }
    #[test]
    fn headless_golden() {
        let _gpu = gpu();
        pollster::block_on(super::golden(false)).unwrap();
    }
    #[test]
    fn composition_golden_rotates_flips_and_stays_below_the_next_image() {
        use super::{Camera, ImageFormat, Item, Rect, Registry, fixture, readback, target};
        use moth_scene::{Composition, Guide};

        let _gpu = gpu();
        pollster::block_on(async {
            let instance =
                wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
            let (_, device, queue) = crate::request_device(&instance, None, false).await.unwrap();
            let mut registry =
                Registry::new(&device, wgpu::TextureFormat::Rgba8Unorm, ImageFormat::Rgba8);
            let mut image = fixture(1, 32);
            for mip in &mut image.mips {
                for pixel in mip.bytes.as_chunks_mut::<4>().0 {
                    *pixel = [0, 0, 0, 255];
                }
            }
            registry.upload(&device, &queue, &image);
            let mut lower = Item::image(
                image.hash,
                Rect {
                    x: 8.5,
                    y: 8.5,
                    width: 32.,
                    height: 32.,
                },
                None,
            );
            lower.transform.rotation = std::f32::consts::FRAC_PI_2;
            lower.transform.flip = [true, false];
            lower.transform.composition = Composition {
                enabled: true,
                guides: Guide::Sinister.bit(),
                color: [255, 0, 0],
                opacity: 100,
                ..Default::default()
            };
            let upper = Item::image(
                image.hash,
                Rect {
                    x: 20.,
                    y: 20.,
                    width: 10.,
                    height: 10.,
                },
                Some(&lower.z),
            );
            let texture = target(&device, 64, 64);
            let view = texture.create_view(&Default::default());
            registry
                .draw(
                    &device,
                    &queue,
                    crate::Target {
                        view: &view,
                        screen: [64.; 2],
                        clip: None,
                        clear: wgpu::Color::TRANSPARENT,
                        opacity: 1.,
                        grid: None,
                    },
                    &[&lower, &upper],
                    Camera::default(),
                )
                .unwrap();
            let pixels = readback(&device, &queue, &texture, 256).unwrap();
            let pixel = |x: usize, y: usize| &pixels[y * 256 + x * 4..][..4];
            for (x, y, expected) in [
                (12, 12, [255, 0, 0, 255]),
                (36, 36, [255, 0, 0, 255]),
                (12, 36, [0, 0, 0, 255]),
                (24, 24, [0, 0, 0, 255]),
                (4, 4, [0; 4]),
            ] {
                assert!(
                    pixel(x, y)
                        .iter()
                        .zip(expected)
                        .all(|(&value, expected)| value.abs_diff(expected) <= 3),
                    "pixel ({x},{y}): {:?}",
                    pixel(x, y)
                );
            }
        });
    }

    #[test]
    fn note_edits_reuse_the_image_layer_and_image_moves_repaint_its_damage() {
        use super::{Camera, ImageFormat, Item, Rect, Registry, fixture, readback, target};

        let _gpu = gpu();
        pollster::block_on(async {
            let instance =
                wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
            let (_, device, queue) = crate::request_device(&instance, None, false).await.unwrap();
            let mut registry =
                Registry::new(&device, wgpu::TextureFormat::Rgba8Unorm, ImageFormat::Rgba8);
            registry.keep_all = true;
            let mut image = fixture(1, 16);
            for mip in &mut image.mips {
                for pixel in mip.bytes.as_chunks_mut::<4>().0 {
                    *pixel = [120, 90, 60, 255];
                }
            }
            registry.upload(&device, &queue, &image);

            let rect = Rect {
                x: 0.,
                y: 0.,
                width: 16.,
                height: 16.,
            };
            let mut item = Item::image(image.hash, rect, None);
            let neighbor = Item::image(image.hash, Rect { y: 40., ..rect }, None);
            let unchecked = Item::text("- [ ] task", rect, None);
            let checked = Item::text("- [x] task", rect, None);
            let texture = target(&device, 64, 64);
            let view = texture.create_view(&Default::default());
            let reference = target(&device, 64, 64);
            let reference_view = reference.create_view(&Default::default());
            let output = crate::Target {
                view: &view,
                screen: [64.; 2],
                clip: None,
                clear: wgpu::Color::TRANSPARENT,
                opacity: 1.,
                grid: Some(crate::Grid {
                    offset: [8., 8.],
                    spacing: 16.,
                    lines: false,
                    color: [1., 1., 1., 0.4],
                    major: 1,
                    minor: 1.,
                    size: 1.,
                }),
            };
            for (note, x, turn, clock_delta) in [
                (&unchecked, 0., 0., 1),
                (&checked, 0., 0., 0),
                (&checked, 24., 0.2, 0),
            ] {
                item.rect.x = x;
                item.transform.rotation = turn;
                let items = [&neighbor, &item, note];
                let before = registry.clock;
                registry
                    .draw_board(&device, &queue, output, &items, Camera::default(), true)
                    .unwrap();
                assert_eq!(registry.clock - before, clock_delta);
                let bytes = readback(&device, &queue, &texture, 256).unwrap();
                registry.draw_images(
                    &device,
                    &queue,
                    crate::Target {
                        view: &reference_view,
                        ..output
                    },
                    &items,
                    Camera::default(),
                );
                let full = readback(&device, &queue, &reference, 256).unwrap();
                assert!(bytes.iter().zip(full).all(|(&a, b)| a.abs_diff(b) <= 2));
            }
        });
    }

    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    #[test]
    fn headless_golden_bc7() {
        let _gpu = gpu();
        pollster::block_on(super::golden_bc7(false)).unwrap();
    }
    #[test]
    fn transparent_overlay_preserves_premultiplied_alpha_and_item_order() {
        let _gpu = gpu();
        pollster::block_on(super::golden_view(
            false,
            0.55,
            wgpu::Color::TRANSPARENT,
            false,
        ))
        .unwrap();
    }
    #[test]
    fn view_image_opacity_preserves_canvas_background() {
        let _gpu = gpu();
        for alpha in [0.4, 1.] {
            for opacity in [0., 0.55, 1.] {
                let clear = wgpu::Color {
                    r: 0.8 * alpha,
                    g: 0.6 * alpha,
                    b: 0.4 * alpha,
                    a: alpha,
                };
                pollster::block_on(super::golden_view(false, opacity, clear, false)).unwrap();
            }
        }
    }
    #[test]
    fn canvas_grid_stays_behind_opaque_images() {
        let _gpu = gpu();
        pollster::block_on(super::golden_view(false, 1., wgpu::Color::BLACK, true)).unwrap();
    }
    #[test]
    fn rotated_cropped_and_mirrored_content_matches_the_scene() {
        let _gpu = gpu();
        pollster::block_on(super::golden_transform(false)).unwrap();
    }
}
