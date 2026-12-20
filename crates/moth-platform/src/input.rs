// SPDX-License-Identifier: GPL-3.0-or-later
//! Raw native pointer events stop here; gestures consume normalized events.
#[cfg(target_os = "linux")]
mod wayland;
#[cfg(target_os = "windows")]
mod windows;
use winit::event::{ElementState, Force, MouseButton, MouseScrollDelta, TouchPhase, WindowEvent};
/// Windows OLE file drops do not carry the release position through winit.
pub const CENTER_FIRST_FILE_DROP: bool = cfg!(target_os = "windows");

/// A pointer's source is preserved for touch-sized hit testing and pen behavior.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    /// Preserves conventional mouse interaction intent.
    Mouse,
    /// Routes contacts through the gesture layer.
    Touch,
    /// Preserves native tablet-tool identity and pressure.
    Pen,
}
/// Buttons map into actions without leaking winit into canvas logic.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Phase {
    /// Updates contact location without starting another gesture.
    Move,
    /// Starts a contact lifecycle.
    Down,
    /// Completes a contact lifecycle.
    Up,
    /// Releases state when a native contact is interrupted.
    Cancel,
}
/// Logical points keep camera behavior independent of monitor density.
#[derive(Clone, Copy, Debug)]
pub struct Pointer {
    /// Associates updates with the same object across operations.
    pub id: u64,
    /// Preserves device intent for gesture and hit-test decisions.
    pub kind: Kind,
    /// Logical points decouple input from monitor density.
    pub position: [f32; 2],
    /// Preserves contact force for pressure-aware tools.
    pub pressure: f32,
    /// Keeps contact lifecycle independent of native event enums.
    pub phase: Phase,
    /// Carries pan intent independently of mouse button conventions.
    pub pan: bool,
    /// Portable button identity: 1 primary/contact, 2 secondary, 3 middle.
    pub button: u8,
}
/// Wheel zoom shares the same gesture layer as two-finger pinch.
pub enum Input {
    /// Wheel pan is normalized here alongside pointer input.
    Pan {
        /// Pointer anchor used to reject scrolling over UI.
        position: [f32; 2],
        /// Logical point delta independent of the native wheel units.
        delta: [f32; 2],
        /// A trackpad stream can continue with inertia after its final event.
        continuous: bool,
        /// End of a continuous scroll gesture.
        finished: bool,
    },
    /// Keeps normalized contacts separate from camera zoom intent.
    Pointer(Pointer),
    /// Shares camera zoom behavior across native wheel sources.
    Zoom {
        /// Anchors zoom beneath the pointer.
        position: [f32; 2],
        /// Multiplicative scale is independent of wheel units.
        factor: f32,
        /// Continuous devices follow the fingers without interpolation.
        continuous: bool,
    },
}
/// A single external image, without reading or changing the system clipboard.
#[derive(Debug)]
pub enum DroppedImage {
    /// Encoded image supplied directly by another application.
    Bytes(Vec<u8>),
    /// An explicit image URL, validated again before download.
    Url(String),
}
/// Native extensions feed the same pointer and import paths as winit.
#[derive(Debug)]
pub enum NativeEvent {
    /// Preserves tablet identity without putting recognition in the gesture layer.
    Pointer(Pointer),
    /// The full native file list is known; its paths follow through the bounded queue.
    DropStarted,
    /// Every path of this drop has reached the application.
    DropFinished,
    /// Hands a local path to the existing background import worker.
    Drop(std::path::PathBuf),
    /// Surface coordinates at release, before the asynchronous import.
    ImageDrop(DroppedImage, [f32; 2]),
    /// Keeps archive reads on the existing background import workers.
    ZipDrop {
        /// Local archive; never fetched from the network.
        archive: std::path::PathBuf,
        /// Exact ZIP entry name, decoded from the drag URL.
        member: String,
    },
    /// Surfaces native backend and transfer failures to the user.
    Error(String),
}
/// Tracks the mouse position because button events do not carry coordinates.
#[derive(Default)]
pub struct Adapter {
    position: [f32; 2],
    pan: bool,
    button: Option<MouseButton>,
    /// Wheel preference: 0 zoom, 1 pan, 2 disabled. Trackpad pan and pinch remain available.
    pub wheel: u8,
    /// Percent zoom per wheel notch (40 logical points); zero uses the legacy default.
    pub zoom_increment: f32,
    shift: bool,
    control: bool,
    #[cfg(target_os = "linux")]
    native: Option<wayland::Native>,
    #[cfg(target_os = "windows")]
    native: Option<windows::Native>,
}
impl Adapter {
    /// Uses the tablet press serial for Wayland window moves and resizing; other backends use winit.
    pub fn drag_window(
        &self,
        window: &winit::window::Window,
        edge: Option<winit::window::ResizeDirection>,
    ) -> Result<(), winit::error::ExternalError> {
        #[cfg(target_os = "linux")]
        if self
            .native
            .as_ref()
            .is_some_and(|native| native.drag_window(window, edge))
        {
            return Ok(());
        }
        match edge {
            Some(edge) => window.drag_resize_window(edge),
            None => window.drag_window(),
        }
    }

    /// Native window gestures can consume the release instead of returning it to the app.
    pub fn release_mouse(&mut self) {
        self.button = None;
        self.pan = false;
    }

    /// Supplements winit where the native backend supplies richer input.
    pub fn attach(
        &mut self,
        window: std::sync::Arc<winit::window::Window>,
        display: winit::event_loop::OwnedDisplayHandle,
        wake: std::sync::Arc<dyn Fn() + Send + Sync>,
    ) -> std::io::Result<()> {
        #[cfg(target_os = "linux")]
        {
            if self.native.is_none() {
                self.native = wayland::Native::new(window, display, wake)?;
            }
        }
        #[cfg(target_os = "windows")]
        {
            let _ = display;
            if self.native.is_none() {
                self.native = windows::Native::new(&window, wake)?;
            }
        }
        #[cfg(not(any(target_os = "linux", target_os = "windows")))]
        let _ = (window, display, wake);
        Ok(())
    }
    /// Drains a bounded native queue without waiting for device or file I/O.
    pub fn native(&self) -> impl Iterator<Item = NativeEvent> + '_ {
        #[cfg(any(target_os = "linux", target_os = "windows"))]
        {
            self.native
                .iter()
                .flat_map(|native| native.events.try_iter())
                .take(256)
        }
        #[cfg(not(any(target_os = "linux", target_os = "windows")))]
        std::iter::empty()
    }
    /// This is the only application code that reads raw native mouse events.
    pub fn event(&mut self, event: &WindowEvent, scale: f64) -> Option<Input> {
        let pointer = match event {
            WindowEvent::ModifiersChanged(modifiers) => {
                self.shift = modifiers.state().shift_key();
                self.control = modifiers.state().control_key();
                return None;
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.position = [(position.x / scale) as f32, (position.y / scale) as f32];
                Pointer {
                    id: 0,
                    kind: Kind::Mouse,
                    position: self.position,
                    pressure: 1.,
                    phase: Phase::Move,
                    pan: self.pan,
                    button: match self.button {
                        Some(MouseButton::Middle) => 3,
                        Some(MouseButton::Right) => 2,
                        _ => 1,
                    },
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                if !matches!(
                    button,
                    MouseButton::Left | MouseButton::Middle | MouseButton::Right
                ) {
                    return None;
                }
                match state {
                    ElementState::Pressed if self.button.is_none() => self.button = Some(*button),
                    ElementState::Released if self.button == Some(*button) => self.button = None,
                    _ => return None,
                }
                self.pan = *button == MouseButton::Middle;
                Pointer {
                    id: 0,
                    kind: Kind::Mouse,
                    position: self.position,
                    pressure: 1.,
                    phase: if *state == ElementState::Pressed {
                        Phase::Down
                    } else {
                        Phase::Up
                    },
                    pan: self.pan,
                    button: match button {
                        MouseButton::Middle => 3,
                        MouseButton::Right => 2,
                        _ => 1,
                    },
                }
            }
            WindowEvent::PinchGesture { delta, .. } => {
                let factor = delta.exp() as f32;
                return (factor.is_finite() && factor > 0.).then_some(Input::Zoom {
                    position: self.position,
                    factor,
                    continuous: true,
                });
            }
            WindowEvent::MouseWheel { delta, phase, .. } => {
                let continuous = matches!(delta, MouseScrollDelta::PixelDelta(_));
                let delta = match delta {
                    MouseScrollDelta::LineDelta(x, y) => [*x * 40., *y * 40.],
                    MouseScrollDelta::PixelDelta(p) => [(p.x / scale) as f32, (p.y / scale) as f32],
                };
                if self.shift || (continuous && !self.control) || self.wheel == 1 {
                    return Some(Input::Pan {
                        continuous,
                        finished: matches!(phase, TouchPhase::Ended | TouchPhase::Cancelled),
                        position: self.position,
                        delta: if self.shift && self.control {
                            [delta[1], delta[0]]
                        } else {
                            delta
                        },
                    });
                }
                if self.wheel == 2 && !continuous {
                    return None;
                }
                let sensitivity = if self.zoom_increment.is_finite()
                    && (1.0..=100.0).contains(&self.zoom_increment)
                {
                    (self.zoom_increment / 100.).ln_1p() / 40.
                } else {
                    0.002
                };
                let y = delta[1];
                return Some(Input::Zoom {
                    position: self.position,
                    factor: (y * sensitivity).exp(),
                    continuous: matches!(
                        event,
                        WindowEvent::MouseWheel {
                            delta: MouseScrollDelta::PixelDelta(_),
                            ..
                        }
                    ),
                });
            }
            WindowEvent::Focused(false) => {
                self.release_mouse();
                Pointer {
                    id: 0,
                    kind: Kind::Mouse,
                    position: self.position,
                    pressure: 0.,
                    phase: Phase::Cancel,
                    pan: false,
                    button: 1,
                }
            }
            WindowEvent::Touch(t) => Pointer {
                id: t.id,
                kind: Kind::Touch,
                position: [(t.location.x / scale) as f32, (t.location.y / scale) as f32],
                pressure: match t.force {
                    Some(Force::Normalized(v)) => pressure(v),
                    Some(Force::Calibrated {
                        force,
                        max_possible_force,
                        ..
                    }) => pressure(force / max_possible_force),
                    None => 1.,
                },
                phase: match t.phase {
                    TouchPhase::Started => Phase::Down,
                    TouchPhase::Moved => Phase::Move,
                    TouchPhase::Ended => Phase::Up,
                    TouchPhase::Cancelled => Phase::Cancel,
                },
                pan: false,
                button: 1,
            },
            _ => return None,
        };
        Some(Input::Pointer(pointer))
    }
}
/// Gestures stay independent of the native event format.
#[derive(Default)]
pub struct Gestures {
    touches: Vec<(u64, [f32; 2])>,
}
/// Pan and pinch deltas can be applied directly to a camera.
pub struct Gesture {
    /// Carries pan intent independently of mouse button conventions.
    pub pan: [f32; 2],
    /// Keeps camera scale available to rendering and input.
    pub zoom: f32,
    /// Keeps pinch zoom stable beneath the contacts.
    pub anchor: [f32; 2],
}
impl Gestures {
    /// Keeps at most two active contacts; extra fingers cannot grow state indefinitely.
    pub fn update(&mut self, p: Pointer) -> Option<Gesture> {
        if p.kind != Kind::Touch {
            return None;
        }
        let before = pair(&self.touches);
        match p.phase {
            Phase::Down if self.touches.iter().any(|t| t.0 == p.id) => {}
            Phase::Down if self.touches.len() < 2 => self.touches.push((p.id, p.position)),
            Phase::Move => {
                if let Some(t) = self.touches.iter_mut().find(|t| t.0 == p.id) {
                    t.1 = p.position;
                }
            }
            Phase::Up | Phase::Cancel => self.touches.retain(|t| t.0 != p.id),
            _ => {}
        }
        let after = pair(&self.touches);
        match (before, after) {
            (Some((a, d)), Some((b, e))) if p.phase == Phase::Move => Some(Gesture {
                pan: [b[0] - a[0], b[1] - a[1]],
                zoom: if d > 1. { e / d } else { 1. },
                anchor: a,
            }),
            _ => None,
        }
    }
    /// Focus loss must release contacts even when the OS sends no touch-up events.
    pub fn cancel(&mut self) {
        self.touches.clear();
    }
    /// Two contacts reserve the pointer stream for camera gestures.
    pub fn active(&self) -> bool {
        self.touches.len() == 2
    }
}
fn pressure(value: f64) -> f32 {
    if value.is_finite() {
        value.clamp(0., 1.) as f32
    } else {
        1.
    }
}
fn pair(t: &[(u64, [f32; 2])]) -> Option<([f32; 2], f32)> {
    if t.len() != 2 {
        return None;
    }
    let a = t[0].1;
    let b = t[1].1;
    Some((
        [(a[0] + b[0]) / 2., (a[1] + b[1]) / 2.],
        (a[0] - b[0]).hypot(a[1] - b[1]),
    ))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_window_handoff_does_not_swallow_the_next_mouse_press() {
        let mut adapter = Adapter::default();
        for button in [MouseButton::Left, MouseButton::Middle] {
            let down = WindowEvent::MouseInput {
                device_id: winit::event::DeviceId::dummy(),
                state: ElementState::Pressed,
                button,
            };
            for _ in 0..3 {
                assert!(
                    matches!(adapter.event(&down, 1.), Some(Input::Pointer(p)) if p.phase == Phase::Down)
                );
                adapter.release_mouse();
                assert!(!adapter.pan);
            }
        }
    }

    #[test]
    fn mouse_button_identity_survives_move_and_release_for_custom_bindings() {
        for (button, expected) in [
            (MouseButton::Left, 1),
            (MouseButton::Right, 2),
            (MouseButton::Middle, 3),
        ] {
            let mut adapter = Adapter::default();
            for state in [ElementState::Pressed, ElementState::Released] {
                let event = WindowEvent::MouseInput {
                    device_id: winit::event::DeviceId::dummy(),
                    state,
                    button,
                };
                let Some(Input::Pointer(pointer)) = adapter.event(&event, 1.) else {
                    panic!("button must normalize");
                };
                assert_eq!(pointer.button, expected);
                if state == ElementState::Pressed {
                    let event = WindowEvent::CursorMoved {
                        device_id: winit::event::DeviceId::dummy(),
                        position: winit::dpi::PhysicalPosition::new(20., 30.),
                    };
                    let Some(Input::Pointer(pointer)) = adapter.event(&event, 1.) else {
                        panic!("move must normalize");
                    };
                    assert_eq!(pointer.button, expected);
                }
            }
        }
    }
    #[test]
    fn wheel_and_trackpad_share_increment_and_reversible_zoom() {
        let mut adapter = Adapter {
            zoom_increment: 25.,
            ..Adapter::default()
        };
        for (delta, scale, expected) in [
            (MouseScrollDelta::LineDelta(0., 1.), 1., 1.25f32),
            (MouseScrollDelta::LineDelta(0., -1.), 1., 0.8),
            (
                MouseScrollDelta::PixelDelta(winit::dpi::PhysicalPosition::new(0., 80.)),
                2.,
                1.25,
            ),
            (
                MouseScrollDelta::PixelDelta(winit::dpi::PhysicalPosition::new(0., 20.)),
                1.,
                1.25f32.sqrt(),
            ),
        ] {
            adapter.control = matches!(delta, MouseScrollDelta::PixelDelta(_));
            let event = WindowEvent::MouseWheel {
                device_id: winit::event::DeviceId::dummy(),
                delta,
                phase: TouchPhase::Moved,
            };
            let Some(Input::Zoom { factor, .. }) = adapter.event(&event, scale) else {
                panic!("expected zoom")
            };
            assert!((factor - expected).abs() < 0.00001);
        }
    }
    #[test]
    fn native_pinch_ignores_invalid_deltas_and_preserves_anchor() {
        let mut adapter = Adapter {
            position: [120., 80.],
            wheel: 2,
            ..Default::default()
        };
        for delta in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert!(
                adapter
                    .event(
                        &WindowEvent::PinchGesture {
                            device_id: winit::event::DeviceId::dummy(),
                            delta,
                            phase: TouchPhase::Moved
                        },
                        1.
                    )
                    .is_none()
            );
        }
        assert!(
            matches!(adapter.event(&WindowEvent::PinchGesture { device_id: winit::event::DeviceId::dummy(), delta: 2f64.ln(), phase: TouchPhase::Moved }, 1.), Some(Input::Zoom { position: [120., 80.], factor, continuous: true }) if (factor - 2.).abs() < f32::EPSILON)
        );
    }
    #[test]
    fn trackpad_pans_and_control_trackpad_zooms() {
        let mut adapter = Adapter::default();
        let event = WindowEvent::MouseWheel {
            device_id: winit::event::DeviceId::dummy(),
            delta: MouseScrollDelta::PixelDelta(winit::dpi::PhysicalPosition::new(0., 20.)),
            phase: TouchPhase::Moved,
        };
        assert!(matches!(
            adapter.event(&event, 1.),
            Some(Input::Pan {
                continuous: true,
                ..
            })
        ));
        adapter.control = true;
        assert!(matches!(
            adapter.event(&event, 1.),
            Some(Input::Zoom {
                continuous: true,
                ..
            })
        ));
        adapter.control = false;
        adapter.wheel = 1;
        let event = WindowEvent::MouseWheel {
            device_id: winit::event::DeviceId::dummy(),
            delta: MouseScrollDelta::PixelDelta(winit::dpi::PhysicalPosition::new(0., 0.)),
            phase: TouchPhase::Ended,
        };
        assert!(matches!(
            adapter.event(&event, 1.),
            Some(Input::Pan {
                continuous: true,
                finished: true,
                ..
            })
        ));
    }
    #[test]
    fn wheel_preferences_and_modifiers_route_through_normalized_pan() {
        let event = WindowEvent::MouseWheel {
            device_id: winit::event::DeviceId::dummy(),
            delta: MouseScrollDelta::LineDelta(1., 2.),
            phase: TouchPhase::Moved,
        };
        let mut adapter = Adapter::default();
        assert!(matches!(adapter.event(&event,1.),Some(Input::Zoom {factor,..}) if factor>1.));
        adapter.wheel = 1;
        assert!(matches!(
            adapter.event(&event, 1.),
            Some(Input::Pan {
                delta: [40., 80.],
                ..
            })
        ));
        adapter.wheel = 2;
        assert!(adapter.event(&event, 1.).is_none());
        adapter.event(
            &WindowEvent::ModifiersChanged(winit::keyboard::ModifiersState::SHIFT.into()),
            1.,
        );
        assert!(matches!(
            adapter.event(&event, 1.),
            Some(Input::Pan {
                delta: [40., 80.],
                ..
            })
        ));
        adapter.event(
            &WindowEvent::ModifiersChanged(
                (winit::keyboard::ModifiersState::SHIFT | winit::keyboard::ModifiersState::CONTROL)
                    .into(),
            ),
            1.,
        );
        assert!(matches!(
            adapter.event(&event, 1.),
            Some(Input::Pan {
                delta: [80., 40.],
                ..
            })
        ));
    }
    #[test]
    fn releasing_another_button_does_not_end_pan() {
        let mut adapter = Adapter::default();
        let button = |state, button| WindowEvent::MouseInput {
            device_id: winit::event::DeviceId::dummy(),
            state,
            button,
        };
        assert!(
            adapter
                .event(&button(ElementState::Pressed, MouseButton::Middle), 1.)
                .is_some()
        );
        assert!(
            adapter
                .event(&button(ElementState::Pressed, MouseButton::Left), 1.)
                .is_none()
        );
        assert!(
            adapter
                .event(&button(ElementState::Released, MouseButton::Left), 1.)
                .is_none()
        );
        assert!(matches!(
            adapter.event(&button(ElementState::Released, MouseButton::Middle), 1.),
            Some(Input::Pointer(Pointer {
                phase: Phase::Up,
                pan: true,
                ..
            }))
        ));
        adapter.event(&button(ElementState::Pressed, MouseButton::Middle), 1.);
        assert!(matches!(
            adapter.event(&WindowEvent::Focused(false), 1.),
            Some(Input::Pointer(Pointer {
                phase: Phase::Cancel,
                ..
            }))
        ));
        assert!(
            adapter
                .event(&button(ElementState::Pressed, MouseButton::Left), 1.)
                .is_some()
        );
    }
    #[test]
    fn touch_adapter_keeps_kind_force_scale_and_lifecycle() {
        let mut adapter = Adapter::default();
        for (native, expected) in [
            (TouchPhase::Started, Phase::Down),
            (TouchPhase::Moved, Phase::Move),
            (TouchPhase::Ended, Phase::Up),
            (TouchPhase::Cancelled, Phase::Cancel),
        ] {
            let event = WindowEvent::Touch(winit::event::Touch {
                device_id: winit::event::DeviceId::dummy(),
                phase: native,
                location: winit::dpi::PhysicalPosition::new(40., 80.),
                force: Some(Force::Normalized(0.375)),
                id: 42,
            });
            let Some(Input::Pointer(p)) = adapter.event(&event, 2.) else {
                panic!("touch must normalize to a pointer");
            };
            assert_eq!((p.id, p.kind, p.phase), (42, Kind::Touch, expected));
            assert_eq!(p.position, [20., 40.]);
            assert_eq!(p.pressure, 0.375);
        }
    }
    #[test]
    fn pressure_is_finite_and_normalized() {
        for (value, expected) in [
            (0.25, 0.25),
            (-1., 0.),
            (2., 1.),
            (f64::NAN, 1.),
            (f64::INFINITY, 1.),
        ] {
            assert_eq!(pressure(value), expected);
        }
    }
    #[test]
    fn duplicate_contacts_and_focus_loss_do_not_leave_a_pinch() {
        let mut g = Gestures::default();
        let p = Pointer {
            id: 1,
            kind: Kind::Touch,
            position: [0., 0.],
            pressure: 1.,
            phase: Phase::Down,
            pan: false,
            button: 1,
        };
        g.update(p);
        g.update(p);
        assert!(!g.active());
        g.update(Pointer { id: 2, ..p });
        assert!(g.active());
        g.cancel();
        assert!(!g.active());
        assert!(
            g.update(Pointer {
                phase: Phase::Move,
                ..p
            })
            .is_none()
        );
    }
    #[test]
    fn pinch_doubles_distance() {
        let mut g = Gestures::default();
        let p = Pointer {
            id: 1,
            kind: Kind::Touch,
            position: [0., 0.],
            pressure: 1.,
            phase: Phase::Down,
            pan: false,
            button: 1,
        };
        g.update(p);
        g.update(Pointer {
            id: 2,
            position: [10., 0.],
            ..p
        });
        let result = g
            .update(Pointer {
                id: 2,
                position: [20., 0.],
                phase: Phase::Move,
                ..p
            })
            .unwrap();
        assert_eq!(result.zoom, 2.);
        assert_eq!(result.pan, [5., 0.]);
    }
}
