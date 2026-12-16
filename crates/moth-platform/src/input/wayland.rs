// SPDX-License-Identifier: GPL-3.0-or-later
//! Supplements winit on its existing connection; never opens a second Wayland client.
use super::{DroppedImage, Kind, NativeEvent as Event, Phase, Pointer};
use crossbeam_channel::{Receiver, Sender, bounded};
use std::{
    collections::HashMap,
    io::{self, Read},
    os::{fd::AsFd, unix::net::UnixStream},
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle, WEnum, delegate_noop, event_created_child,
    protocol::{
        wl_callback, wl_data_device, wl_data_device_manager, wl_data_offer, wl_registry, wl_seat,
    },
};
use wayland_protocols::wp::tablet::zv2::client::{
    zwp_tablet_manager_v2 as manager, zwp_tablet_pad_group_v2 as group,
    zwp_tablet_pad_ring_v2 as ring, zwp_tablet_pad_strip_v2 as strip, zwp_tablet_pad_v2 as pad,
    zwp_tablet_seat_v2 as seat, zwp_tablet_tool_v2 as tool, zwp_tablet_v2 as tablet,
};
use winit::{
    raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle},
    window::Window,
};

const LIMIT: usize = 64;
const URI_LIST: &str = "text/uri-list";
// Prefer actual pixels, then the image inside a link over the link destination.
const FORMATS: &[&str] = &[
    "image/png",
    "image/jpeg",
    "image/webp",
    "image/gif",
    "image/avif",
    "image/bmp",
    "text/html",
    "text/html;charset=utf-8",
    URI_LIST,
    "text/plain;charset=utf-8",
    "text/plain",
];
const MAX_URI_BYTES: usize = 64 * 1024 * 1024;

pub struct Native {
    pub events: Receiver<Event>,
    stop: Arc<AtomicBool>,
    _shutdown: Sender<()>,
    pen_press: Arc<Mutex<Option<(wl_seat::WlSeat, u32)>>>,
}
impl Native {
    pub fn new(
        window: Arc<Window>,
        owned_display: winit::event_loop::OwnedDisplayHandle,
        wake: Arc<dyn Fn() + Send + Sync>,
    ) -> io::Result<Option<Self>> {
        let display = match window.display_handle().map_err(io::Error::other)?.as_raw() {
            RawDisplayHandle::Wayland(h) => h.display.as_ptr() as usize,
            _ => return Ok(None),
        };
        let surface = match window.window_handle().map_err(io::Error::other)?.as_raw() {
            RawWindowHandle::Wayland(h) => h.surface.as_ptr() as usize,
            _ => return Ok(None),
        };
        let (send, events) = bounded(256);
        let stop = Arc::new(AtomicBool::new(false));
        let (shutdown, shutting_down) = bounded(0);
        let pen_press = Arc::new(Mutex::new(None));
        let native = Self {
            pen_press: pen_press.clone(),
            events,
            stop: stop.clone(),
            _shutdown: shutdown,
        };
        std::thread::Builder::new()
            .name("wayland-input".into())
            .spawn(move || {
                // SAFETY: the owned display and window outlive every guest proxy and worker.
                let backend = unsafe {
                    wayland_backend::client::Backend::from_foreign_display(display as *mut _)
                };
                let conn = Connection::from_backend(backend);
                let mut queue = conn.new_event_queue();
                let qh = queue.handle();
                let registry = conn.display().get_registry(&qh, ());
                let mut state = match State::new(
                    surface,
                    send.clone(),
                    wake.clone(),
                    conn.clone(),
                    Some(owned_display.clone()),
                    shutting_down,
                ) {
                    Ok(state) => state,
                    Err(error) => {
                        let _ = send.send(Event::Error(error.to_string()));
                        wake();
                        return;
                    }
                };
                state.pen_press = pen_press;
                while !stop.load(Ordering::Acquire) {
                    if let Err(error) = queue.blocking_dispatch(&mut state) {
                        state.emit(Event::Error(error.to_string()));
                        break;
                    }
                }
                state.cleanup(&conn);
                let _ = conn.backend().destroy_object(&registry.id());
                let _ = conn.flush();
                drop(state);
                drop(queue);
                drop(conn);
                drop(window);
                drop(owned_display);
            })?;
        Ok(Some(native))
    }
    pub fn drag_window(
        &self,
        window: &Window,
        edge: Option<winit::window::ResizeDirection>,
    ) -> bool {
        use wayland_protocols::xdg::shell::client::xdg_toplevel::XdgToplevel;
        use winit::platform::wayland::WindowExtWayland;
        let press = self.pen_press.lock().ok().and_then(|press| press.clone());
        let Some((seat, serial)) = press else {
            return false;
        };
        let Some(toplevel) = window.xdg_toplevel() else {
            return false;
        };
        let Some(backend) = seat.backend().upgrade() else {
            return false;
        };
        let conn = Connection::from_backend(backend);
        // SAFETY: winit owns this live toplevel on the seat's shared display; the proxy is borrowed only here.
        let id = unsafe {
            wayland_backend::client::ObjectId::from_ptr(
                XdgToplevel::interface(),
                toplevel.as_ptr().cast(),
            )
        };
        let Ok(id) = id else { return false };
        let Ok(toplevel) = XdgToplevel::from_id(&conn, id) else {
            return false;
        };
        match edge {
            Some(edge) => toplevel.resize(&seat, serial, resize_edge(edge)),
            None => toplevel._move(&seat, serial),
        }
        true
    }
}
fn resize_edge(
    edge: winit::window::ResizeDirection,
) -> wayland_protocols::xdg::shell::client::xdg_toplevel::ResizeEdge {
    use wayland_protocols::xdg::shell::client::xdg_toplevel::ResizeEdge;
    use winit::window::ResizeDirection::*;
    match edge {
        North => ResizeEdge::Top,
        South => ResizeEdge::Bottom,
        East => ResizeEdge::Right,
        West => ResizeEdge::Left,
        NorthEast => ResizeEdge::TopRight,
        NorthWest => ResizeEdge::TopLeft,
        SouthEast => ResizeEdge::BottomRight,
        SouthWest => ResizeEdge::BottomLeft,
    }
}

impl Drop for Native {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

#[derive(Default)]
struct Tool {
    seat: Option<wl_seat::WlSeat>,
    position: [f32; 2],
    pressure: f32,
    pressure_capable: bool,
    kind: Option<Kind>,
    focused: bool,
    down: bool,
    /// The tip or side button that started the current press.
    press: Option<u8>,
    phases: std::collections::VecDeque<(Phase, u8)>,
}
/// Side buttons in the portable numbering: upper acts as secondary (2), lower
/// as middle (3), matching libinput's pointer emulation. Unknown buttons are
/// ignored.
fn side_button(code: u32) -> Option<u8> {
    const BTN_STYLUS: u32 = 0x14b;
    const BTN_STYLUS2: u32 = 0x14c;
    match code {
        BTN_STYLUS => Some(3),
        BTN_STYLUS2 => Some(2),
        _ => None,
    }
}
impl Tool {
    fn phase(&mut self, phase: Phase) {
        let button = self.press.unwrap_or(1);
        self.queue(phase, button);
    }
    fn queue(&mut self, phase: Phase, button: u8) {
        if self.phases.back().is_some_and(|(p, _)| *p == Phase::Move) {
            self.phases.pop_back();
        }
        if self.phases.len() < 8 {
            self.phases.push_back((phase, button));
        } else {
            self.phases.clear();
            self.phases.push_back((Phase::Cancel, button));
            self.focused = false;
            self.down = false;
            self.press = None;
        }
    }
    fn cancel(&mut self) {
        self.down = false;
        self.phase(Phase::Cancel);
        self.press = None;
    }
    /// The first of tip contact and side button starts a press; the others
    /// are ignored until it ends, like a mouse holding one button.
    fn press(&mut self, button: u8) {
        if self.press.is_none() {
            self.press = Some(button);
            self.queue(Phase::Down, button);
        }
    }
    fn release(&mut self, button: u8) {
        if self.press == Some(button) {
            self.press = None;
            self.queue(Phase::Up, button);
        }
    }
    fn frame(&mut self, id: u64) -> Option<Pointer> {
        let kind = self.kind?;
        let (phase, button) = self.phases.pop_front()?;
        Some(Pointer {
            id,
            kind,
            position: self.position,
            pressure: if matches!(phase, Phase::Up | Phase::Cancel)
                || (phase == Phase::Move && !self.down)
            {
                0.
            } else if self.pressure_capable {
                self.pressure
            } else {
                1.
            },
            phase,
            pan: false,
            button,
        })
    }
}
struct Offer {
    proxy: wl_data_offer::WlDataOffer,
    format: Option<usize>,
    position: [f32; 2],
    copy: bool,
}
struct State {
    pen_press: Arc<Mutex<Option<(wl_seat::WlSeat, u32)>>>,
    surface: usize,
    send: Sender<Event>,
    wake: Arc<dyn Fn() + Send + Sync>,
    manager: Option<manager::ZwpTabletManagerV2>,
    data_manager: Option<wl_data_device_manager::WlDataDeviceManager>,
    seats: Vec<(
        u32,
        wl_seat::WlSeat,
        Option<seat::ZwpTabletSeatV2>,
        Option<wl_data_device::WlDataDevice>,
    )>,
    tools: HashMap<tool::ZwpTabletToolV2, Tool>,
    tablets: Vec<tablet::ZwpTabletV2>,
    offers: HashMap<wl_data_offer::WlDataOffer, Offer>,
    drags: HashMap<wl_data_device::WlDataDevice, wl_data_offer::WlDataOffer>,
    transfer: Sender<(Offer, UnixStream)>,
    drop_thread: Option<std::thread::JoinHandle<()>>,
}
impl State {
    fn new(
        surface: usize,
        send: Sender<Event>,
        wake: Arc<dyn Fn() + Send + Sync>,
        conn: Connection,
        display: Option<winit::event_loop::OwnedDisplayHandle>,
        shutdown: Receiver<()>,
    ) -> io::Result<Self> {
        let (transfer, requests) = bounded::<(Offer, UnixStream)>(1);
        let notify = wake.clone();
        let output = send.clone();
        let drop_thread = std::thread::Builder::new()
            .name("wayland-drop".into())
            .spawn(move || {
                let _display = display;
                loop {
                    let request = crossbeam_channel::select! {
                        recv(shutdown) -> _ => {
                            // Wake the input reader without polling or doing I/O on the UI thread.
                            let queue = conn.new_event_queue::<State>();
                            conn.display().sync(&queue.handle(), ());
                            let _ = conn.flush();
                            break;
                        }
                        recv(requests) -> request => request,
                    };
                    let Ok((offer, stream)) = request else {
                        break;
                    };
                    let mime =
                        FORMATS[offer.format.expect("only accepted offers reach the worker")];
                    let result = read_drop(stream, mime, offer.position);
                    let offer = offer.proxy;
                    match result {
                        Ok(paths) => {
                            if offer.version() >= 3 {
                                offer.finish();
                            }
                            if output.send(Event::DropStarted).is_err() {
                                break;
                            }
                            notify();
                            for path in paths {
                                if output.send(path).is_err() {
                                    break;
                                }
                                notify();
                            }
                            let _ = output.send(Event::DropFinished);
                            notify();
                        }
                        Err(error) => {
                            let _ = output.send(Event::Error(error.to_string()));
                            notify();
                        }
                    }
                    offer.destroy();
                    let _ = conn.flush();
                }
            })?;
        Ok(Self {
            pen_press: Arc::new(Mutex::new(None)),
            surface,
            send,
            wake,
            manager: None,
            data_manager: None,
            seats: Vec::new(),
            tools: HashMap::new(),
            tablets: Vec::new(),
            offers: HashMap::new(),
            drags: HashMap::new(),
            transfer,
            drop_thread: Some(drop_thread),
        })
    }
    fn emit(&self, event: Event) {
        if let Event::Pointer(p) = &event {
            tracing::trace!(?p, "native pointer");
        }
        if self.send.send(event).is_ok() {
            (self.wake)();
        }
    }
    fn bind_seats(&mut self, qh: &QueueHandle<Self>) {
        for (_, seat, tablet, data) in &mut self.seats {
            if tablet.is_none()
                && let Some(manager) = &self.manager
            {
                *tablet = Some(manager.get_tablet_seat(seat, qh, ()));
            }
            if data.is_none()
                && let Some(manager) = &self.data_manager
            {
                *data = Some(manager.get_data_device(seat, qh, ()));
            }
        }
    }
    fn cleanup(&mut self, conn: &Connection) {
        self.drags.clear();
        for (tool, _) in self.tools.drain() {
            tool.destroy();
        }
        for tablet in self.tablets.drain(..) {
            tablet.destroy();
        }
        for (_, offer) in self.offers.drain() {
            offer.proxy.destroy();
        }
        for (_, seat, tablet, data) in self.seats.drain(..) {
            if let Some(tablet) = tablet {
                tablet.destroy();
            }
            if let Some(data) = data {
                if data.version() >= 2 {
                    data.release();
                } else {
                    let _ = conn.backend().destroy_object(&data.id());
                }
            }
            if seat.version() >= 5 {
                seat.release();
            } else {
                let _ = conn.backend().destroy_object(&seat.id());
            }
        }
        if let Some(manager) = self.data_manager.take() {
            let _ = conn.backend().destroy_object(&manager.id());
        }
        if let Some(manager) = self.manager.take() {
            manager.destroy();
        }
    }
}
impl Drop for State {
    fn drop(&mut self) {
        let (closed, _) = bounded(0);
        drop(std::mem::replace(&mut self.transfer, closed));
        if let Some(thread) = self.drop_thread.take()
            && thread.join().is_err()
        {
            tracing::error!("Wayland drop worker panicked");
        }
    }
}
fn read_drop(mut stream: UnixStream, mime: &str, position: [f32; 2]) -> io::Result<Vec<Event>> {
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut bytes = Vec::new();
    loop {
        stream.set_read_timeout(Some(
            deadline
                .saturating_duration_since(Instant::now())
                .max(Duration::from_millis(1)),
        ))?;
        let mut block = [0; 4096];
        let n = match stream.read(&mut block) {
            Ok(n) => n,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                ) =>
            {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "Wayland drop timed out",
                ));
            }
            Err(error) => return Err(error),
        };
        if n == 0 {
            break;
        }
        if bytes.len() + n > MAX_URI_BYTES {
            return Err(io::Error::other("Wayland drop exceeds 64 MiB"));
        }
        bytes.extend_from_slice(&block[..n]);
        if Instant::now() >= deadline {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "Wayland drop timed out",
            ));
        }
    }
    if mime.starts_with("image/") {
        return Ok(vec![Event::ImageDrop(DroppedImage::Bytes(bytes), position)]);
    }
    let text = std::str::from_utf8(&bytes)
        .map_err(io::Error::other)?
        .trim_end_matches('\0');
    let web_image = |html, text| {
        let url = crate::clipboard_web::source(html, text).map_err(io::Error::other)?;
        Ok(vec![Event::ImageDrop(
            DroppedImage::Url(url.into()),
            position,
        )])
    };
    if mime.starts_with("text/html") {
        return web_image(Some(text), None);
    }
    if mime != URI_LIST {
        return web_image(None, Some(text));
    }
    let mut paths = Vec::new();
    let mut lines = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'));
    while let Some(line) = lines.next() {
        let url = url::Url::parse(line).map_err(io::Error::other)?;
        if paths.len() == crate::MAX_IMPORT_FILES {
            return Err(io::Error::other("Wayland drop exceeds 100000 files"));
        }
        // A single drag must never trigger a batch of network requests.
        if matches!(url.scheme(), "http" | "https") {
            if !paths.is_empty() || lines.next().is_some() {
                return Err(io::Error::other("Expected a single image URL"));
            }
            return web_image(None, Some(line));
        }
        if !matches!(url.scheme(), "file" | "zip")
            || url.query().is_some()
            || url.fragment().is_some()
            || !url.username().is_empty()
            || url.password().is_some()
            || url.port().is_some()
        {
            return Err(io::Error::other("Drop requires plain local file URLs"));
        }
        if url.scheme() == "zip" {
            paths.push(zip_drop(url)?);
            continue;
        }
        let path = url
            .to_file_path()
            .map_err(|_| io::Error::other("Drop requires local file URLs"))?;
        use std::os::unix::ffi::OsStrExt;
        if path.as_os_str().as_bytes().contains(&0) {
            return Err(io::Error::other("Drop path contains NUL"));
        }
        paths.push(Event::Drop(path));
    }
    Ok(paths)
}

fn zip_drop(mut url: url::Url) -> io::Result<Event> {
    if url.host_str().is_some_and(|host| host != "localhost") {
        return Err(io::Error::other("Drop requires a local ZIP archive"));
    }
    // Decode percent escapes once, using the same local-path rules as ordinary drops.
    let local = format!("file://{}", url.path());
    url = url::Url::parse(&local).map_err(io::Error::other)?;
    let path = url
        .to_file_path()
        .map_err(|_| io::Error::other("Invalid ZIP path"))?;
    let text = path
        .to_str()
        .ok_or_else(|| io::Error::other("Invalid ZIP path"))?;
    if text.contains('\0') {
        return Err(io::Error::other("Drop path contains NUL"));
    }
    // shortcut: split at the first .zip/; resolve real archive boundaries when supporting nested archives.
    let split = text
        .to_ascii_lowercase()
        .find(".zip/")
        .ok_or_else(|| io::Error::other("Drop requires a ZIP archive entry"))?
        + 4;
    let member = &text[split + 1..];
    if member.is_empty()
        || member
            .split('/')
            .any(|part| matches!(part, ".." | "." | ""))
    {
        return Err(io::Error::other("Invalid ZIP entry path"));
    }
    Ok(Event::ZipDrop {
        archive: PathBuf::from(&text[..split]),
        member: member.into(),
    })
}

impl Dispatch<wl_registry::WlRegistry, ()> for State {
    fn event(
        s: &mut Self,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &(),
        conn: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        match event {
            wl_registry::Event::Global {
                name,
                interface,
                version,
            } => match interface.as_str() {
                "wl_seat" if s.seats.len() < LIMIT => {
                    s.seats.push((
                        name,
                        registry.bind(name, version.min(7), qh, ()),
                        None,
                        None,
                    ));
                }
                "wl_data_device_manager" if s.data_manager.is_none() => {
                    s.data_manager = Some(registry.bind(name, version.min(3), qh, ()))
                }
                "zwp_tablet_manager_v2" if s.manager.is_none() => {
                    s.manager = Some(registry.bind(name, 1, qh, ()))
                }
                _ => (),
            },
            wl_registry::Event::GlobalRemove { name } => {
                if let Some(i) = s.seats.iter().position(|(n, ..)| *n == name) {
                    let (_, seat, tablet, data) = s.seats.swap_remove(i);
                    if let Some(tablet) = tablet {
                        tablet.destroy();
                    }
                    if let Some(data) = data {
                        if let Some(offer) = s.drags.remove(&data) {
                            s.offers.remove(&offer);
                            offer.destroy();
                        }
                        if data.version() >= 2 {
                            data.release();
                        } else {
                            let _ = conn.backend().destroy_object(&data.id());
                        }
                    }
                    if seat.version() >= 5 {
                        seat.release();
                    } else {
                        let _ = conn.backend().destroy_object(&seat.id());
                    }
                }
            }
            _ => (),
        }
        s.bind_seats(qh);
    }
}
impl Dispatch<seat::ZwpTabletSeatV2, ()> for State {
    fn event(
        s: &mut Self,
        tablet_seat: &seat::ZwpTabletSeatV2,
        event: seat::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            seat::Event::ToolAdded { id } => {
                if s.tools.len() < LIMIT {
                    s.tools.insert(
                        id,
                        Tool {
                            seat: s
                                .seats
                                .iter()
                                .find(|(_, _, tablet, _)| tablet.as_ref() == Some(tablet_seat))
                                .map(|(_, seat, _, _)| seat.clone()),
                            ..Tool::default()
                        },
                    );
                } else {
                    id.destroy();
                }
            }
            seat::Event::TabletAdded { id } => {
                if s.tablets.len() < LIMIT {
                    s.tablets.push(id);
                } else {
                    id.destroy();
                }
            }
            seat::Event::PadAdded { id } => id.destroy(),
            _ => (),
        }
    }
    event_created_child!(State, seat::ZwpTabletSeatV2, [0 => (tablet::ZwpTabletV2, ()), 1 => (tool::ZwpTabletToolV2, ()), 2 => (pad::ZwpTabletPadV2, ())]);
}
impl Dispatch<tool::ZwpTabletToolV2, ()> for State {
    fn event(
        s: &mut Self,
        proxy: &tool::ZwpTabletToolV2,
        event: tool::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some(t) = s.tools.get_mut(proxy) else {
            return;
        };
        match event {
            tool::Event::Type {
                tool_type: WEnum::Value(kind),
            } => {
                t.kind = Some(match kind {
                    tool::Type::Mouse | tool::Type::Lens => Kind::Mouse,
                    tool::Type::Finger => Kind::Touch,
                    _ => Kind::Pen,
                });
            }
            tool::Event::Capability {
                capability: WEnum::Value(tool::Capability::Pressure),
            } => t.pressure_capable = true,
            tool::Event::ProximityIn { surface, .. } => {
                t.focused = surface.id().as_ptr() as usize == s.surface;
                t.down = false;
                t.press = None;
                t.pressure = 0.;
            }
            tool::Event::Motion { x, y } if t.focused => {
                t.position = [x as f32, y as f32];
                if t.phases.is_empty() {
                    t.phase(Phase::Move);
                }
            }
            tool::Event::Pressure { pressure } if t.focused => {
                t.pressure = pressure.min(65535) as f32 / 65535.;
                if t.phases.is_empty() {
                    t.phase(Phase::Move);
                }
            }
            tool::Event::Down { serial } if t.focused => {
                if let Ok(mut press) = s.pen_press.lock() {
                    *press = t.seat.clone().map(|seat| (seat, serial));
                }
                t.down = true;
                t.press(1);
            }
            tool::Event::Up if t.focused => {
                if let Ok(mut press) = s.pen_press.lock() {
                    *press = None;
                }
                t.down = false;
                t.release(1);
            }
            tool::Event::Button {
                button,
                state: WEnum::Value(state),
                ..
            } if t.focused => {
                if let Some(button) = side_button(button) {
                    if state == tool::ButtonState::Pressed {
                        t.press(button);
                    } else {
                        t.release(button);
                    }
                }
            }
            tool::Event::ProximityOut => {
                if let Ok(mut press) = s.pen_press.lock() {
                    *press = None;
                }
                if t.focused && (t.down || t.press.is_some()) {
                    t.cancel();
                } else if t.focused {
                    t.phase(Phase::Cancel);
                }
                t.focused = false;
                t.down = false;
                t.press = None;
            }
            tool::Event::Frame { .. } => {
                let mut pointers = Vec::new();
                while let Some(p) = t.frame(u64::from(proxy.id().protocol_id())) {
                    pointers.push(p);
                }
                for p in pointers {
                    s.emit(Event::Pointer(p));
                }
            }
            tool::Event::Removed => {
                if t.focused || t.down {
                    t.cancel();
                }
                let mut pointers = Vec::new();
                while let Some(p) = t.frame(u64::from(proxy.id().protocol_id())) {
                    pointers.push(p);
                }
                for p in pointers {
                    s.emit(Event::Pointer(p));
                }
                s.tools.remove(proxy);
                proxy.destroy();
            }
            _ => (),
        }
    }
}
impl Dispatch<tablet::ZwpTabletV2, ()> for State {
    fn event(
        s: &mut Self,
        proxy: &tablet::ZwpTabletV2,
        event: tablet::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if matches!(event, tablet::Event::Removed) {
            s.tablets.retain(|t| t != proxy);
            proxy.destroy();
        }
    }
}
impl Dispatch<wl_data_offer::WlDataOffer, ()> for State {
    fn event(
        s: &mut Self,
        proxy: &wl_data_offer::WlDataOffer,
        event: wl_data_offer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let Some(offer) = s.offers.get_mut(proxy) {
            match event {
                wl_data_offer::Event::Offer { mime_type } => {
                    if let Some(rank) = FORMATS.iter().position(|&mime| mime == mime_type)
                        && offer.format.is_none_or(|old| rank < old)
                    {
                        offer.format = Some(rank);
                    }
                }
                wl_data_offer::Event::Action {
                    dnd_action: WEnum::Value(action),
                } => offer.copy = action == wl_data_device_manager::DndAction::Copy,
                _ => (),
            }
        }
    }
}
impl Dispatch<wl_data_device::WlDataDevice, ()> for State {
    fn event(
        s: &mut Self,
        device: &wl_data_device::WlDataDevice,
        event: wl_data_device::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_data_device::Event::DataOffer { id } => {
                if s.offers.len() < LIMIT {
                    s.offers.insert(
                        id.clone(),
                        Offer {
                            proxy: id,
                            format: None,
                            position: [0.; 2],
                            copy: false,
                        },
                    );
                } else {
                    id.destroy();
                }
            }
            wl_data_device::Event::Enter {
                serial,
                surface,
                x,
                y,
                id,
                ..
            } => {
                if let Some(offer) = id.as_ref() {
                    let format = s.offers.get_mut(offer).and_then(|o| {
                        o.position = [x as f32, y as f32];
                        if surface.id().as_ptr() as usize != s.surface {
                            o.format = None;
                        }
                        o.format
                    });
                    offer.accept(serial, format.map(|i| FORMATS[i].into()));
                    if offer.version() >= 3 {
                        let action = if format.is_some() {
                            wl_data_device_manager::DndAction::Copy
                        } else {
                            wl_data_device_manager::DndAction::empty()
                        };
                        offer.set_actions(action, action);
                    }
                }
                if let Some(offer) = id {
                    s.drags.insert(device.clone(), offer);
                }
            }
            wl_data_device::Event::Motion { x, y, .. } => {
                if let Some(o) = s.drags.get(device).and_then(|id| s.offers.get_mut(id)) {
                    o.position = [x as f32, y as f32];
                }
            }
            wl_data_device::Event::Leave => {
                if let Some(offer) = s.drags.remove(device)
                    && s.offers.remove(&offer).is_some()
                {
                    offer.destroy();
                }
            }
            wl_data_device::Event::Drop => {
                if let Some(offer) = s.drags.remove(device) {
                    let Some(data) = s
                        .offers
                        .remove(&offer)
                        .filter(|o| offer.version() < 3 || o.copy)
                    else {
                        offer.destroy();
                        return;
                    };
                    let Some(format) = data.format else {
                        offer.destroy();
                        return;
                    };
                    match UnixStream::pair() {
                        Ok((read, write)) => {
                            offer.receive(FORMATS[format].into(), write.as_fd());
                            if s.transfer.try_send((data, read)).is_err() {
                                offer.destroy();
                                s.emit(Event::Error("Wayland drop worker is busy".into()));
                            }
                        }
                        Err(error) => {
                            offer.destroy();
                            s.emit(Event::Error(error.to_string()));
                        }
                    }
                }
            }
            wl_data_device::Event::Selection { id: Some(offer) } => {
                s.offers.remove(&offer);
                offer.destroy();
            }
            _ => (),
        }
    }
    event_created_child!(State, wl_data_device::WlDataDevice, [0 => (wl_data_offer::WlDataOffer, ())]);
}
delegate_noop!(State: ignore wl_seat::WlSeat);
delegate_noop!(State: ignore wl_data_device_manager::WlDataDeviceManager);
delegate_noop!(State: ignore manager::ZwpTabletManagerV2);
impl Dispatch<pad::ZwpTabletPadV2, ()> for State {
    fn event(
        _: &mut Self,
        _: &pad::ZwpTabletPadV2,
        event: pad::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let pad::Event::Group { pad_group } = event {
            pad_group.destroy();
        }
    }
    event_created_child!(State, pad::ZwpTabletPadV2, [0 => (group::ZwpTabletPadGroupV2, ())]);
}
impl Dispatch<group::ZwpTabletPadGroupV2, ()> for State {
    fn event(
        _: &mut Self,
        _: &group::ZwpTabletPadGroupV2,
        event: group::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            group::Event::Ring { ring } => ring.destroy(),
            group::Event::Strip { strip } => strip.destroy(),
            _ => (),
        }
    }
    event_created_child!(State, group::ZwpTabletPadGroupV2, [1 => (ring::ZwpTabletPadRingV2, ()), 2 => (strip::ZwpTabletPadStripV2, ())]);
}
delegate_noop!(State: ignore ring::ZwpTabletPadRingV2);
delegate_noop!(State: ignore strip::ZwpTabletPadStripV2);
delegate_noop!(State: ignore wl_callback::WlCallback);

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    #[test]
    fn stylus_resize_maps_every_window_edge() {
        use wayland_protocols::xdg::shell::client::xdg_toplevel::ResizeEdge;
        use winit::window::ResizeDirection::*;
        for (direction, expected) in [
            (North, ResizeEdge::Top),
            (South, ResizeEdge::Bottom),
            (East, ResizeEdge::Right),
            (West, ResizeEdge::Left),
            (NorthEast, ResizeEdge::TopRight),
            (NorthWest, ResizeEdge::TopLeft),
            (SouthEast, ResizeEdge::BottomRight),
            (SouthWest, ResizeEdge::BottomLeft),
        ] {
            assert_eq!(resize_edge(direction), expected);
        }
    }

    #[test]
    fn native_drop_accepts_one_web_image_or_a_local_file_list() {
        fn decode(mime: &str, bytes: &[u8]) -> io::Result<Vec<Event>> {
            let (read, mut write) = UnixStream::pair()?;
            write.write_all(bytes)?;
            drop(write);
            read_drop(read, mime, [0.; 2])
        }
        let files = decode(
            URI_LIST,
            b"# files\r\nfile:///tmp/a%20b.png\r\nfile://localhost/tmp/c.png\r\n",
        )
        .unwrap();
        assert!(
            matches!(files.as_slice(), [Event::Drop(a), Event::Drop(b)] if a == &PathBuf::from("/tmp/a b.png") && b == &PathBuf::from("/tmp/c.png"))
        );
        for mime in [URI_LIST, "text/plain"] {
            let events = decode(mime, b"https://example.com/a.png?q=1#part\r\n").unwrap();
            assert!(
                matches!(events.as_slice(), [Event::ImageDrop(DroppedImage::Url(url), _)] if url == "https://example.com/a.png?q=1")
            );
        }
        let bytes = decode("image/png", b"\x89PNG\0").unwrap();
        assert!(
            matches!(bytes.as_slice(), [Event::ImageDrop(DroppedImage::Bytes(data), _)] if data == b"\x89PNG\0")
        );
        for input in [
            b"https://user:pass@example.com/a.png".as_slice(),
            b"https://example.com/a.png\nhttps://example.com/b.png",
            b"file:///tmp/a\nhttps://example.com/b.png",
            b"file://other/tmp/a",
            b"file:///tmp/%00",
            b"file:///tmp/a?query",
            b"\xff",
            b"not a URL",
        ] {
            assert!(decode(URI_LIST, input).is_err(), "{input:?}");
        }
    }
    #[test]
    fn zip_drop_decodes_kde_urls_and_rejects_remote_and_traversal_paths() {
        let (read, mut write) = UnixStream::pair().unwrap();
        write.write_all(b"zip:/tmp/refs%20art.ZIP/folder/%D0%BA%D0%BE%D1%82%23.png\r\nfile:///tmp/local.png\r\n").unwrap();
        drop(write);
        let events = read_drop(read, URI_LIST, [0.; 2]).unwrap();
        assert!(matches!(&events[0], Event::ZipDrop { archive, member }
            if archive == &PathBuf::from("/tmp/refs art.ZIP") && member == "folder/кот#.png"));
        assert!(
            matches!(&events[1], Event::Drop(path) if path == &PathBuf::from("/tmp/local.png"))
        );
        for input in [
            "zip://remote/tmp/a.zip/image.png",
            "zip:/tmp/a.zip/%2e%2e%2fimage.png",
            "zip:/tmp/a.zip/%00.png",
            "zip:/tmp/a.zip/",
            "zip:/tmp/a.tar/image.png",
        ] {
            assert!(
                zip_drop(url::Url::parse(input).unwrap()).is_err(),
                "{input}"
            );
        }
    }
    #[test]
    fn uri_list_accepts_large_batches_and_enforces_import_budget() {
        for count in [
            1024,
            1025,
            crate::MAX_IMPORT_FILES,
            crate::MAX_IMPORT_FILES + 1,
        ] {
            let (read, mut write) = UnixStream::pair().unwrap();
            let writer = std::thread::spawn(move || {
                let _ = write.write_all("file:///tmp/a.png\r\n".repeat(count).as_bytes());
            });
            let result = read_drop(read, URI_LIST, [0.; 2]);
            writer.join().unwrap();
            if count <= crate::MAX_IMPORT_FILES {
                let events = result.unwrap();
                assert_eq!(events.len(), count);
                assert!(events.iter().all(|event|
                    matches!(event, Event::Drop(path) if path == &PathBuf::from("/tmp/a.png"))));
            } else {
                assert!(result.unwrap_err().to_string().contains("100000 files"));
            }
        }
    }
    #[test]
    fn uri_transfer_has_a_hard_byte_limit_and_empty_transfer_has_no_paths() {
        let (read, mut write) = UnixStream::pair().unwrap();
        let writer = std::thread::spawn(move || {
            let _ = io::copy(
                &mut io::repeat(b'a').take(MAX_URI_BYTES as u64 + 1),
                &mut write,
            );
        });
        assert!(
            read_drop(read, URI_LIST, [0.; 2])
                .unwrap_err()
                .to_string()
                .contains("64 MiB")
        );
        writer.join().unwrap();
        let (read, write) = UnixStream::pair().unwrap();
        read.shutdown(std::net::Shutdown::Read).unwrap();
        drop(write);
        // An empty transfer has no paths and never fabricates an import.
        assert!(read_drop(read, URI_LIST, [0.; 2]).unwrap().is_empty());
    }
    #[test]
    fn an_unresponsive_drop_source_times_out() {
        let (read, _source) = UnixStream::pair().unwrap();
        assert_eq!(
            read_drop(read, URI_LIST, [0.; 2]).unwrap_err().kind(),
            io::ErrorKind::TimedOut
        );
    }
    #[test]
    fn tablet_frame_preserves_pressure_and_contact_end_before_proximity_out() {
        let mut tool = Tool {
            focused: true,
            down: true,
            pressure_capable: true,
            kind: Some(Kind::Pen),
            pressure: 0.25,
            phases: [(Phase::Down, 1)].into(),
            ..Tool::default()
        };
        let p = tool.frame(42).unwrap();
        assert_eq!(
            (p.kind, p.id, p.pressure, p.phase),
            (Kind::Pen, 42, 0.25, Phase::Down)
        );
        assert!(super::super::Gestures::default().update(p).is_none());
        // An up and proximity-out may be delivered in the same protocol frame.
        tool.phase(Phase::Up);
        tool.cancel();
        assert_eq!(tool.frame(42).unwrap().phase, Phase::Up);
        assert_eq!(tool.frame(42).unwrap().phase, Phase::Cancel);
    }
    #[test]
    fn side_buttons_press_while_hovering_and_own_the_press_until_released() {
        let mut tool = Tool {
            focused: true,
            kind: Some(Kind::Pen),
            ..Tool::default()
        };
        let next = |tool: &mut Tool| {
            let p = tool.frame(7).unwrap();
            (p.phase, p.button)
        };
        // Lower button while hovering pans; the tip touching meanwhile is ignored.
        tool.press(side_button(0x14b).unwrap());
        tool.down = true;
        tool.press(1);
        tool.release(1);
        tool.release(3);
        assert_eq!(next(&mut tool), (Phase::Down, 3));
        assert_eq!(next(&mut tool), (Phase::Up, 3));
        assert!(tool.frame(7).is_none());
        // A tip drag keeps button 1 even if a side button is pressed during it.
        tool.press(1);
        tool.press(side_button(0x14c).unwrap());
        tool.release(2);
        tool.release(1);
        assert_eq!(next(&mut tool), (Phase::Down, 1));
        assert_eq!(next(&mut tool), (Phase::Up, 1));
        assert!(tool.frame(7).is_none());
        assert_eq!(side_button(0x14c), Some(2));
        assert_eq!(side_button(0x110), None);
    }
}

#[cfg(test)]
mod native_tests;
