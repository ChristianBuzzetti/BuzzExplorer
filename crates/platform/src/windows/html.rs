// Copyright (C) 2026 Christian Buzzetti
// SPDX-License-Identifier: AGPL-3.0-only
// Additional terms under section 7 of the license: see NOTICE.

//! An HTML file drawn as a page, for the preview pane and Quick Look, by the web engine that comes
//! with Windows (WebView2). The page is laid out in a window nobody sees and comes back as
//! pictures, so nothing in it can be pressed.
//!
//! A file someone downloaded is not to be trusted, and looking at one must not tell anybody:
//!
//! - No frame, form, plugin or download is let through, and the page can't go anywhere else.
//! - Its scripts run, as many a page is made by them, unless Windows marked the file as come from
//!   elsewhere ([`runs_scripts`]).
//! - It has no way out: every request is answered here ([`answer`]), under an address that doesn't
//!   exist ([`HOST`]). A content policy says the same to the page, and the engine is started with
//!   no names to look up and a proxy that isn't there, for what doesn't come as a request.
//! - What it shows of its own (pictures, styles, fonts) is read from its folder and the one above
//!   only, and never from the cloud: that would download the file.
//!
//! One thread has the engine, started for the first page and closed after a while without any, as
//! its processes take memory. Background threads only.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::path::{Component, Path, PathBuf};
use std::rc::Rc;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use arke_core::thumbs::Thumbnail;
use base64::Engine as _;
use parking_lot::Mutex;
use webview2_com::Microsoft::Web::WebView2::Win32 as wv;
use webview2_com::{
    CallDevToolsProtocolMethodCompletedHandler, CoreWebView2EnvironmentOptions,
    CreateCoreWebView2ControllerCompletedHandler, CreateCoreWebView2EnvironmentCompletedHandler,
    NavigationCompletedEventHandler, NavigationStartingEventHandler,
    NewWindowRequestedEventHandler, WebResourceRequestedEventHandler,
};
use windows_058::Win32::Foundation::{E_FAIL, HWND, RECT};
use windows_058::Win32::System::Com::{
    COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree, CoUninitialize,
};
use windows_058::Win32::System::WinRT::EventRegistrationToken;
use windows_058::Win32::UI::Shell::SHCreateMemStream;
use windows_058::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, DispatchMessageW, MSG, MsgWaitForMultipleObjects, PM_REMOVE,
    PeekMessageW, QS_ALLINPUT, TranslateMessage, WINDOW_EX_STYLE, WS_POPUP,
};
use windows_058::core::{Error, HSTRING, Interface as _, PCWSTR, PWSTR, Result, w};

use crate::error::PlatformError;
use crate::types::HtmlRender;

/// The address pages are shown under. `.invalid` never names a computer (RFC 2606).
const HOST: &str = "https://page.invalid/";
/// The largest page, and the largest of the files it shows.
const MAX_FILE: u64 = 8 * 1024 * 1024;
/// How long a page may take to load; one that takes longer is shown as far as it got.
const LOAD_TIME: Duration = Duration::from_secs(6);
/// How long the engine may take to start, and to draw a slice.
const STEP_TIME: Duration = Duration::from_secs(15);
/// The engine closes after this long without a page.
const IDLE: Duration = Duration::from_secs(45);
/// Pixels of a page drawn at most, 128 MB of them; the rest of a long one is left out.
const MAX_PIXELS: f64 = 32. * 1024. * 1024.;
/// The height of a slice in device pixels: graphics cards have a largest picture.
const SLICE: f64 = 2048.;
/// The widest a page that doesn't fit the room is laid out, in CSS pixels.
const MAX_WIDE: f64 = 3840.;

/// What a page may use, told to the engine too.
const POLICY: &str = "default-src 'none'; img-src 'self' data:; style-src 'self' 'unsafe-inline'; \
                      font-src 'self' data:; form-action 'none'; base-uri 'none'";

/// The same for a page whose scripts run: its own and those beside it, which still reach nothing.
const SCRIPTED: &str = "default-src 'none'; img-src 'self' data: blob:; \
                        style-src 'self' 'unsafe-inline'; font-src 'self' data:; \
                        script-src 'self' 'unsafe-inline'; form-action 'none'; base-uri 'none'";
/// How often a page made by scripts is looked at, until it is the same twice, and for how long.
const SETTLE: Duration = Duration::from_millis(120);
const SETTLES: u32 = 20;
/// The most text taken from a page.
const MAX_TEXT: usize = 32 * 1024 * 1024;

/// What the engine is started with. What a script could send past the proxy has no way either. It draws without the graphics card: with it, a window that isn't
/// shown gets one frame a second, and each picture waits for the next.
const ARGUMENTS: &str = "--host-resolver-rules=\"MAP * ~NOTFOUND\" \
                         --proxy-server=127.0.0.1:9 --proxy-bypass-list=\"<-loopback>\" \
                         --disable-background-networking --disable-component-update \
                         --disable-sync --no-first-run --dns-prefetch-disable --no-pings \
                         --force-webrtc-ip-handling-policy=disable_non_proxied_udp \
                         --disable-gpu";

/// Calls the engine, a COM object of this thread.
macro_rules! com {
    ($call:expr) => {{
        // SAFETY: the object is alive and used on the thread that made it; what is passed outlives
        // the call.
        unsafe { $call }
    }};
}

/// What a job is for.
enum Wanted {
    Picture(flume::Sender<std::result::Result<HtmlRender, String>>),
    Text(flume::Sender<std::result::Result<String, String>>),
}

impl Wanted {
    fn fail(self, why: String) {
        let _ = match self {
            Self::Picture(reply) => reply.send(Err(why)).is_ok(),
            Self::Text(reply) => reply.send(Err(why)).is_ok(),
        };
    }
}

/// A page to draw or to read.
struct Job {
    path: PathBuf,
    scripts: bool,
    /// Its room in CSS pixels, and the pixels of the screen for each.
    width: f64,
    height: f64,
    scale: f64,
    /// How many times as large, as a browser zooms.
    zoom: f64,
    wanted: Wanted,
}

/// Whether the page's scripts run: not when Windows marked it as come from the internet or another
/// place not trusted.
fn runs_scripts(path: &Path) -> bool {
    arke_core::archive::zone_of(path).is_none_or(|zone| zone < 3)
}

/// Has the engine's thread do `job`, starting it if there is none.
fn send(mut job: Job) -> std::io::Result<()> {
    static JOBS: OnceLock<Mutex<Option<flume::Sender<Job>>>> = OnceLock::new();
    let mut jobs = JOBS.get_or_init(Mutex::default).lock();
    if let Some(sender) = &*jobs {
        match sender.send(job) {
            Ok(()) => return Ok(()),
            // The thread ended: another one starts.
            Err(flume::SendError(back)) => job = back,
        }
    }
    let (sender, receiver) = flume::unbounded();
    let _ = sender.send(job);
    std::thread::Builder::new()
        .name("html-page".into())
        .spawn(move || serve(&receiver))?;
    *jobs = Some(sender);
    drop(jobs);
    Ok(())
}

/// What the engine's thread answers.
fn heard<T: 'static>(
    answer: &flume::Receiver<std::result::Result<T, String>>,
) -> std::result::Result<T, PlatformError> {
    answer
        .recv()
        .unwrap_or_else(|e| Err(e.to_string()))
        .map_err(|why| PlatformError::Io(std::io::Error::other(why)))
}

/// Draws the page `path` for a room `width` and `height` logical pixels large at `scale` device
/// pixels each: all of the page, and at least as high as the room. The file must be on this
/// computer. `zoom`ed, it is laid out in that much less room, and one that doesn't fit comes back
/// wider than its room. Background thread.
pub fn render_page(
    path: &Path,
    (width, height): (f32, f32),
    scale: f32,
    zoom: f32,
) -> std::result::Result<HtmlRender, PlatformError> {
    let (reply, answer) = flume::bounded(1);
    send(Job {
        path: path.to_path_buf(),
        scripts: runs_scripts(path),
        width: f64::from(width).clamp(200., MAX_WIDE),
        height: f64::from(height).clamp(200., MAX_WIDE),
        scale: f64::from(scale).clamp(0.5, 4.),
        zoom: f64::from(zoom).clamp(0.25, 5.),
        wanted: Wanted::Picture(reply),
    })?;
    heard(&answer)
}

/// The text of the page `path` as its scripts leave it; empty when they don't run, as the file
/// itself has it all then. The file must be on this computer. Background thread.
pub fn page_text(path: &Path) -> std::result::Result<String, PlatformError> {
    if !runs_scripts(path) {
        return Ok(String::new());
    }
    let (reply, answer) = flume::bounded(1);
    send(Job {
        path: path.to_path_buf(),
        scripts: true,
        width: 1280.,
        height: 900.,
        scale: 1.,
        zoom: 1.,
        wanted: Wanted::Text(reply),
    })?;
    heard(&answer)
}

/// The room of a page, as in [`Job`].
struct Room {
    width: f64,
    height: f64,
    scale: f64,
    zoom: f64,
}

/// The engine's thread: draws the pages asked for until there are none for a while.
fn serve(jobs: &flume::Receiver<Job>) {
    // SAFETY: this thread's own COM init; CoUninitialize only on success.
    let com = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let mut engine: Option<Engine> = None;
    let mut last = Instant::now();
    let mut waiting: VecDeque<Job> = VecDeque::new();
    while last.elapsed() < IDLE {
        // The engine's own messages go on between pages.
        pump();
        let mut job = waiting.pop_front();
        if job.is_none() {
            job = jobs.recv_timeout(Duration::from_millis(100)).ok();
        }
        let Some(job) = job else {
            if jobs.is_disconnected() {
                break;
            }
            continue;
        };
        waiting.extend(jobs.try_iter());
        // Someone stepping through files wants the last one; the others are let go.
        let drawing = |job: &Job| matches!(job.wanted, Wanted::Picture(_));
        if drawing(&job) && waiting.iter().any(drawing) {
            job.wanted.fail("another page was asked for".to_owned());
            continue;
        }
        let started = engine.take().map_or_else(Engine::start, Ok);
        let ended = match (started, job.wanted) {
            (Err(e), wanted) => {
                wanted.fail(e.message());
                None
            }
            (Ok(started), Wanted::Picture(reply)) => {
                let room = Room {
                    width: job.width,
                    height: job.height,
                    scale: job.scale,
                    zoom: job.zoom,
                };
                let mut drawn = started.draw(&job.path, job.scripts, &room);
                // Its scripts may be what keeps it from being drawn.
                let mut kept = drawn.is_ok().then_some(started);
                if kept.is_none()
                    && job.scripts
                    && let Ok(other) = Engine::start()
                {
                    drawn = other.draw(&job.path, false, &room);
                    kept = drawn.is_ok().then_some(other);
                }
                let _ = reply.send(drawn.map_err(|e| e.message()));
                kept
            }
            (Ok(started), Wanted::Text(reply)) => {
                let text = started.text(&job.path, job.width, job.height);
                let kept = text.is_ok().then_some(started);
                let _ = reply.send(text.map_err(|e| e.message()));
                kept
            }
        };
        // One that failed may be broken for the next page too.
        engine = ended;
        last = Instant::now();
    }
    drop(engine);
    pump();
    if com.is_ok() {
        // SAFETY: pairs with the successful CoInitializeEx above.
        unsafe { CoUninitialize() };
    }
}

/// Handles the messages waiting for this thread.
fn pump() {
    let mut msg = MSG::default();
    // SAFETY: `msg` is a live MSG of this thread.
    while unsafe { PeekMessageW(&raw mut msg, None, 0, 0, PM_REMOVE) }.as_bool() {
        // SAFETY: the message just taken from the queue.
        let _ = unsafe { TranslateMessage(&raw const msg) };
        // SAFETY: as above.
        unsafe { DispatchMessageW(&raw const msg) };
    }
}

/// Handles messages until `done` gives something, or for `time`.
fn wait<T>(time: Duration, mut done: impl FnMut() -> Option<T>) -> Option<T> {
    let until = Instant::now() + time;
    loop {
        pump();
        if let Some(out) = done() {
            return Some(out);
        }
        if Instant::now() >= until {
            return None;
        }
        // SAFETY: waits for this thread's messages, on no handles.
        unsafe { MsgWaitForMultipleObjects(None, false, 20, QS_ALLINPUT) };
    }
}

fn late(what: &str) -> Error {
    Error::new(E_FAIL, format!("the web engine took too long to {what}"))
}

/// The window the page is laid out in: never shown.
struct Hidden(HWND);

impl Drop for Hidden {
    fn drop(&mut self) {
        // SAFETY: the window this thread made.
        let _ = unsafe { DestroyWindow(self.0) };
    }
}

/// The page being drawn, and how its loading ended.
#[derive(Default)]
struct Shown {
    path: RefCell<PathBuf>,
    scripts: Cell<bool>,
    /// The page itself was let through: it goes nowhere else.
    begun: Cell<bool>,
    loaded: Cell<bool>,
    /// The empty page after the last one is on its way.
    leaving: Cell<bool>,
}

struct Engine {
    controller: wv::ICoreWebView2Controller,
    view: wv::ICoreWebView2,
    shown: Rc<Shown>,
    // After the controller, which is in it.
    _window: Hidden,
}

impl Drop for Engine {
    fn drop(&mut self) {
        let _ = com!(self.controller.Close());
    }
}

impl Engine {
    fn start() -> Result<Self> {
        // SAFETY: a plain window of a system class, owned by this thread.
        let window = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("Static"),
                PCWSTR::null(),
                WS_POPUP,
                0,
                0,
                800,
                600,
                None,
                None,
                None,
                None,
            )
        }?;
        let window = Hidden(window);
        let environment = Self::environment()?;
        let controller = Self::controller(&environment, window.0)?;
        let bounds = RECT {
            left: 0,
            top: 0,
            right: 800,
            bottom: 600,
        };
        com!(controller.SetBounds(bounds))?;
        com!(controller.SetIsVisible(true))?;
        let view = com!(controller.CoreWebView2())?;
        let settings = com!(view.Settings())?;
        com!(settings.SetIsScriptEnabled(false))?;
        com!(settings.SetIsWebMessageEnabled(false))?;
        com!(settings.SetAreHostObjectsAllowed(false))?;
        com!(settings.SetAreDefaultScriptDialogsEnabled(false))?;
        com!(settings.SetAreDevToolsEnabled(false))?;
        com!(settings.SetIsStatusBarEnabled(false))?;
        let shown = Rc::new(Shown::default());
        Self::confine(&view, &environment, &shown)?;
        let engine = Self {
            controller,
            view,
            shown,
            _window: window,
        };
        // A page that prints itself would open the system's window for it.
        engine.ask("Page.enable", &serde_json::json!({}))?;
        engine.ask(
            "Page.addScriptToEvaluateOnNewDocument",
            &serde_json::json!({ "source": "window.print = () => {};" }),
        )?;
        Ok(engine)
    }

    fn environment() -> Result<wv::ICoreWebView2Environment> {
        let options = CoreWebView2EnvironmentOptions::default();
        // SAFETY: the options were just made, and nothing else has them.
        unsafe { options.set_additional_browser_arguments(ARGUMENTS.to_owned()) };
        let options: wv::ICoreWebView2EnvironmentOptions = options.into();
        let folder = crate::paths::web_engine_dir()
            .map_or_else(HSTRING::new, |dir| HSTRING::from(dir.as_os_str()));
        let made = Rc::new(RefCell::new(None));
        let out = Rc::clone(&made);
        let handler =
            CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(move |code, made| {
                *out.borrow_mut() =
                    Some(code.and_then(|()| made.ok_or_else(|| Error::from(E_FAIL))));
                Ok(())
            }));
        com!(wv::CreateCoreWebView2EnvironmentWithOptions(
            PCWSTR::null(),
            &folder,
            &options,
            &handler
        ))?;
        wait(STEP_TIME, || made.borrow_mut().take()).unwrap_or_else(|| Err(late("start")))
    }

    /// A view that keeps nothing once it closes.
    fn controller(
        environment: &wv::ICoreWebView2Environment,
        window: HWND,
    ) -> Result<wv::ICoreWebView2Controller> {
        let environment: wv::ICoreWebView2Environment10 = environment.cast()?;
        let options = com!(environment.CreateCoreWebView2ControllerOptions())?;
        com!(options.SetIsInPrivateModeEnabled(true))?;
        let made = Rc::new(RefCell::new(None));
        let out = Rc::clone(&made);
        let handler =
            CreateCoreWebView2ControllerCompletedHandler::create(Box::new(move |code, made| {
                *out.borrow_mut() =
                    Some(code.and_then(|()| made.ok_or_else(|| Error::from(E_FAIL))));
                Ok(())
            }));
        com!(environment.CreateCoreWebView2ControllerWithOptions(window, &options, &handler))?;
        wait(STEP_TIME, || made.borrow_mut().take()).unwrap_or_else(|| Err(late("start")))
    }

    /// Lets the view load the page shown and what is its own, and nothing else.
    fn confine(
        view: &wv::ICoreWebView2,
        environment: &wv::ICoreWebView2Environment,
        shown: &Rc<Shown>,
    ) -> Result<()> {
        let mut token = EventRegistrationToken::default();
        com!(
            view.AddWebResourceRequestedFilter(w!("*"), wv::COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL)
        )?;
        let (page, environment) = (Rc::clone(shown), environment.clone());
        let handler = WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
            let Some(args) = args else {
                return Ok(());
            };
            let request = com!(args.Request())?;
            let mut uri = PWSTR::null();
            com!(request.Uri(&raw mut uri))?;
            let uri = taken(uri);
            let scripts = page.scripts.get();
            let (body, kind) = answer(&page.path.borrow(), &uri, scripts).unwrap_or_default();
            let policy = if scripts { SCRIPTED } else { POLICY };
            let found = !kind.is_empty();
            // SAFETY: copies the bytes into a stream of its own.
            let stream = unsafe { SHCreateMemStream(Some(&body)) };
            let headers = HSTRING::from(format!(
                "Content-Type: {}\r\nContent-Security-Policy: {policy}\r\n\
                 X-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer",
                if found { kind } else { "text/plain" }
            ));
            let (status, reason) = if found {
                (200, w!("OK"))
            } else {
                (404, w!("Not Found"))
            };
            let response = com!(environment.CreateWebResourceResponse(
                stream.as_ref(),
                status,
                reason,
                &headers
            ))?;
            com!(args.SetResponse(&response))
        }));
        com!(view.add_WebResourceRequested(&handler, &raw mut token))?;

        let page = Rc::clone(shown);
        let handler = NavigationStartingEventHandler::create(Box::new(move |_, args| {
            // The page once; a refresh or a jump elsewhere is not followed.
            match args {
                Some(args) if page.begun.replace(true) => com!(args.SetCancel(true)),
                _ => Ok(()),
            }
        }));
        com!(view.add_NavigationStarting(&handler, &raw mut token))?;
        let handler = NavigationStartingEventHandler::create(Box::new(|_, args| {
            args.map_or(Ok(()), |args| com!(args.SetCancel(true)))
        }));
        com!(view.add_FrameNavigationStarting(&handler, &raw mut token))?;
        let handler = NewWindowRequestedEventHandler::create(Box::new(|_, args| {
            args.map_or(Ok(()), |args| com!(args.SetHandled(true)))
        }));
        com!(view.add_NewWindowRequested(&handler, &raw mut token))?;
        let page = Rc::clone(shown);
        let handler = NavigationCompletedEventHandler::create(Box::new(move |_, _| {
            page.loaded.set(true);
            Ok(())
        }));
        com!(view.add_NavigationCompleted(&handler, &raw mut token))?;
        Ok(())
    }

    /// Asks the engine something in its own protocol (the one its developer tools use).
    fn ask(&self, method: &str, params: &serde_json::Value) -> Result<serde_json::Value> {
        let said = Rc::new(RefCell::new(None));
        let out = Rc::clone(&said);
        let handler =
            CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |code, json| {
                *out.borrow_mut() = Some(code.map(|()| json));
                Ok(())
            }));
        let (name, params) = (HSTRING::from(method), HSTRING::from(params.to_string()));
        com!(
            self.view
                .CallDevToolsProtocolMethod(&name, &params, &handler)
        )?;
        let json = wait(STEP_TIME, || said.borrow_mut().take()).ok_or_else(|| late("draw"))??;
        serde_json::from_str(&json).map_err(|e| Error::new(E_FAIL, e.to_string()))
    }

    /// Gives the page a window `width` × `height` CSS pixels large.
    fn lay_out(&self, width: f64, height: f64, scale: f64) -> Result<()> {
        self.ask(
            "Emulation.setDeviceMetricsOverride",
            &serde_json::json!({
                "width": width.round(), "height": height.round(),
                "deviceScaleFactor": scale, "mobile": false,
            }),
        )?;
        Ok(())
    }

    /// The whole page's size in CSS pixels.
    fn size(&self) -> Result<(f64, f64)> {
        let metrics = self.ask("Page.getLayoutMetrics", &serde_json::json!({}))?;
        let size = &metrics["cssContentSize"];
        match (size["width"].as_f64(), size["height"].as_f64()) {
            (Some(width), Some(height)) => Ok((width.max(1.), height.max(1.))),
            _ => Err(Error::new(E_FAIL, "the web engine gave no size")),
        }
    }

    /// Opens the page `path`, laid out as [`Self::lay_out`] was told before.
    fn open(&self, path: &Path, scripts: bool) -> Result<()> {
        // The end of the empty page's loading must not pass for this one's.
        if self.shown.leaving.replace(false) {
            wait(LOAD_TIME, || self.shown.loaded.get().then_some(()));
        }
        self.shown.path.replace(path.to_path_buf());
        self.shown.scripts.set(scripts);
        self.shown.begun.set(false);
        self.shown.loaded.set(false);
        // Holds from the next page on.
        let settings = com!(self.view.Settings())?;
        com!(settings.SetIsScriptEnabled(scripts))?;
        com!(self.view.Navigate(&HSTRING::from(address(path))))?;
        wait(LOAD_TIME, || self.shown.loaded.get().then_some(()));
        if scripts {
            self.settle()?;
        }
        Ok(())
    }

    /// Waits until a page that scripts make is the same as a moment before.
    fn settle(&self) -> Result<()> {
        let mut before = None;
        for _ in 0..SETTLES {
            let now = self.value(
                "document.getElementsByTagName('*').length + ' ' \
                 + (document.body ? document.body.scrollHeight : 0)",
            )?;
            if before.as_ref() == Some(&now) {
                break;
            }
            before = Some(now);
            wait(SETTLE, || None::<()>);
        }
        Ok(())
    }

    /// What `expression` is in the page.
    fn value(&self, expression: &str) -> Result<serde_json::Value> {
        let mut said = self.ask(
            "Runtime.evaluate",
            &serde_json::json!({
                "expression": expression, "returnByValue": true, "timeout": 10_000,
            }),
        )?;
        Ok(said["result"]["value"].take())
    }

    /// Leaves the page: it isn't kept in the engine, and its next one starts from nothing.
    fn leave(&self) {
        self.shown.begun.set(false);
        self.shown.loaded.set(false);
        let left = com!(self.view.Navigate(w!("about:blank")));
        self.shown.leaving.set(left.is_ok());
    }

    fn text(&self, path: &Path, width: f64, height: f64) -> Result<String> {
        self.lay_out(width, height, 1.)?;
        self.open(path, true)?;
        let text = self.value(&format!(
            "(document.body ? document.body.innerText : '').slice(0, {MAX_TEXT})"
        ))?;
        self.leave();
        Ok(text.as_str().unwrap_or_default().to_owned())
    }

    fn draw(&self, path: &Path, scripts: bool, job: &Room) -> Result<HtmlRender> {
        let mut width = (job.width / job.zoom).max(160.);
        let mut scale = job.scale * job.zoom;
        let tall = |width: f64| (width * job.height / job.width).ceil();
        self.lay_out(width, tall(width), scale)?;
        self.open(path, scripts)?;
        let (mut wide, mut high) = self.size()?;
        // Wider than its room whatever the room (a fixed layout): shrunk to fit it.
        if wide > width + 1. {
            width = wide.min(MAX_WIDE);
            scale = (job.scale * job.zoom * job.width / width).max(0.25);
            self.lay_out(width, tall(width), scale)?;
            (wide, high) = self.size()?;
        }
        let wide = wide.min(width);
        let shown = high.min((MAX_PIXELS / (wide * scale * scale)).floor());
        let step = (SLICE / scale).floor().max(1.);
        let mut slices = Vec::new();
        let mut top = 0.;
        while top < shown {
            let part = step.min(shown - top);
            let shot = self.ask(
                "Page.captureScreenshot",
                &serde_json::json!({
                    "format": "png", "captureBeyondViewport": true, "optimizeForSpeed": true,
                    "clip": { "x": 0, "y": top, "width": wide, "height": part, "scale": 1 },
                }),
            )?;
            let png = shot["data"]
                .as_str()
                .and_then(|text| base64::engine::general_purpose::STANDARD.decode(text).ok());
            let png = png.ok_or_else(|| Error::new(E_FAIL, "the web engine gave no picture"))?;
            let drawn = arke_core::thumbs::load_image(&png, image::ImageFormat::Png)
                .map_err(|e| Error::new(E_FAIL, e.to_string()))?
                .into_rgba8();
            slices.push(Thumbnail {
                width: drawn.width(),
                height: drawn.height(),
                rgba: drawn.into_raw(),
            });
            top += part;
        }
        self.leave();
        Ok(HtmlRender {
            slices,
            cut: shown < high - 1.,
        })
    }
}

/// The text of a string the engine gave, and lets go of it.
fn taken(text: PWSTR) -> String {
    if text.is_null() {
        return String::new();
    }
    // SAFETY: a string the engine ended with a zero.
    let out = unsafe { text.to_string() }.unwrap_or_default();
    // SAFETY: the engine leaves it to the caller to free, once.
    unsafe { CoTaskMemFree(Some(text.0.cast_const().cast())) };
    out
}

/// The address `path` is shown under: its folders are the address's, so that what the page names
/// beside or above it is found there.
fn address(path: &Path) -> String {
    let mut out = HOST.to_owned();
    let mut first = true;
    for part in path.components() {
        let text = match part {
            Component::Prefix(prefix) => prefix.as_os_str().to_string_lossy().into_owned(),
            Component::Normal(name) => name.to_string_lossy().into_owned(),
            _ => continue,
        };
        if !std::mem::take(&mut first) {
            out.push('/');
        }
        for byte in text.bytes() {
            if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.') {
                out.push(byte as char);
            } else {
                out.push('%');
                for half in [byte >> 4, byte & 15] {
                    out.push(char::from_digit(half.into(), 16).unwrap_or('0'));
                }
            }
        }
    }
    out
}

/// The file an address of [`HOST`] stands for.
fn file_of(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix(HOST)?;
    let rest = rest.split(['?', '#']).next()?;
    let mut bytes = Vec::with_capacity(rest.len());
    let mut from = rest.bytes();
    while let Some(byte) = from.next() {
        if byte == b'%' {
            let (high, low) = (from.next()?, from.next()?);
            let digit = |c: u8| (c as char).to_digit(16);
            bytes.push(u8::try_from(digit(high)? * 16 + digit(low)?).ok()?);
        } else {
            bytes.push(byte);
        }
    }
    let text = String::from_utf8(bytes).ok()?.replace('/', "\\");
    // A drive of this computer: no server, no device.
    let mut chars = text.chars();
    let drive =
        chars.next()?.is_ascii_alphabetic() && chars.next()? == ':' && chars.next()? == '\\';
    let plain = !text.chars().skip(2).any(|c| c == ':')
        && Path::new(&text)
            .components()
            .all(|part| !matches!(part, Component::ParentDir | Component::CurDir));
    (drive && plain).then(|| PathBuf::from(text))
}

/// What the page `page` gets for `uri`: the bytes and their type; a script only where `scripts` run.
/// `None`: nothing.
fn answer(page: &Path, uri: &str, scripts: bool) -> Option<(Vec<u8>, &'static str)> {
    let file = file_of(uri)?;
    if file == page {
        let bytes = read(&file)?;
        let kind = page_type(&file, std::str::from_utf8(&bytes).is_ok());
        return Some((bytes, kind));
    }
    let kind = match extension(&file).as_str() {
        "js" | "mjs" if scripts => "text/javascript",
        _ => resource_type(&file)?,
    };
    // Links followed on both sides, so none leads out of the page's folders.
    let folder = page.parent()?;
    let near = folder
        .parent()
        // Not the whole drive for a page in a folder at its top.
        .filter(|above| above.parent().is_some())
        .unwrap_or(folder);
    let real = std::fs::canonicalize(&file).ok()?;
    if !real.starts_with(std::fs::canonicalize(near).ok()?) {
        return None;
    }
    Some((read(&file)?, kind))
}

/// The file's bytes, if it is a plain file on this disk of a size to show.
fn read(file: &Path) -> Option<Vec<u8>> {
    use std::io::Read as _;
    use std::os::windows::fs::MetadataExt as _;
    /// `FILE_ATTRIBUTE_OFFLINE`, `_RECALL_ON_OPEN` and `_RECALL_ON_DATA_ACCESS`: in the cloud only.
    const ELSEWHERE: u32 = 0x1000 | 0x4_0000 | 0x40_0000;
    let meta = std::fs::metadata(file).ok()?;
    if !meta.is_file() || meta.len() > MAX_FILE || meta.file_attributes() & ELSEWHERE != 0 {
        return None;
    }
    let mut bytes = Vec::new();
    let opened = std::fs::File::open(file).ok()?;
    opened.take(MAX_FILE).read_to_end(&mut bytes).ok()?;
    Some(bytes)
}

fn extension(file: &Path) -> String {
    let ext = file.extension().unwrap_or_default();
    ext.to_string_lossy().to_lowercase()
}

/// The page's type, with its encoding when that can be told: many a page saved as UTF-8 doesn't say
/// so, and the engine would guess another.
fn page_type(file: &Path, utf8: bool) -> &'static str {
    match (extension(file).as_str(), utf8) {
        ("xhtml", _) => "application/xhtml+xml",
        (_, true) => "text/html; charset=utf-8",
        (_, false) => "text/html",
    }
}

/// The type of what a page may show of its folder; `None` for anything else.
fn resource_type(file: &Path) -> Option<&'static str> {
    Some(match extension(file).as_str() {
        "css" => "text/css",
        "png" => "image/png",
        "jpg" | "jpeg" | "jfif" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "bmp" => "image/bmp",
        "ico" => "image/x-icon",
        "svg" => "image/svg+xml",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_gives_its_file_back() {
        let path = Path::new(r"C:\Mis cosas\año #1\página 100%.html");
        assert_eq!(file_of(&address(path)).as_deref(), Some(path));
    }

    #[test]
    fn only_files_of_this_computer_have_an_address() {
        for uri in [
            "https://example.com/C:/a.png",
            "https://page.invalid/server/share/a.png",
            "https://page.invalid//server/share/a.png",
            "https://page.invalid/C%3A/a/..%5C..%5Cb.png",
            "https://page.invalid/C%3A/a.png%3Astream",
            "https://page.invalid/%5C%5C.%5Cpipe%5Cx",
            "file:///C:/a.png",
            "https://page.invalid/",
        ] {
            assert_eq!(file_of(uri), None, "{uri}");
        }
    }

    #[test]
    fn a_page_gets_only_pictures_styles_and_fonts_near_it() {
        let tmp = tempfile::tempdir().unwrap();
        let site = tmp.path().join("all").join("site").join("pages");
        std::fs::create_dir_all(&site).unwrap();
        let page = site.join("a.html");
        let own = |path: &Path| answer(&page, &address(path), false).map(|(_, kind)| kind);
        for name in ["a.html", "b.html", "b.png", "b.txt", "b.js"] {
            std::fs::write(site.join(name), name).unwrap();
        }
        std::fs::write(site.parent().unwrap().join("up.css"), "x").unwrap();
        std::fs::write(tmp.path().join("all").join("far.png"), "x").unwrap();
        assert_eq!(own(&page), Some("text/html; charset=utf-8"));
        assert_eq!(own(&site.join("b.png")), Some("image/png"));
        assert_eq!(
            own(&site.parent().unwrap().join("up.css")),
            Some("text/css")
        );
        for name in ["b.html", "b.txt", "b.js", "gone.png"] {
            assert_eq!(own(&site.join(name)), None, "{name}");
        }
        assert_eq!(own(&tmp.path().join("all").join("far.png")), None);
        let script = address(&site.join("b.js"));
        assert_eq!(answer(&page, &script, true).unwrap().1, "text/javascript");
    }

    /// The real engine: a style beside the page is shown, its script runs unless the file came from
    /// the internet, and nothing it names on the network is asked for.
    #[test]
    #[ignore = "starts the web engine of this computer"]
    fn a_page_is_drawn_without_the_network() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let port = listener.local_addr().unwrap().port();
        let tmp = tempfile::tempdir().unwrap();
        let page = tmp.path().join("página de prueba.html");
        std::fs::write(
            tmp.path().join("a.css"),
            "body{margin:0;background:#00ff00}",
        )
        .unwrap();
        let out = format!("http://127.0.0.1:{port}");
        std::fs::write(
            &page,
            format!(
                "<!doctype html><link rel=stylesheet href=a.css><link rel=preconnect href='{out}'>\
                 <link rel=stylesheet href='{out}/a.css'><meta http-equiv=refresh content='0;url={out}/r'>\
                 <img src='{out}/a.png'><iframe src='{out}/f'></iframe>\
                 <div style='height:3000px'></div>\
                 <script>document.body.style.background='#ff0000';\
                 document.body.append('made by it');fetch('{out}/s').catch(()=>0);\
                 location='{out}/l'</script>"
            ),
        )
        .unwrap();
        let corner = |drawn: &HtmlRender| {
            let last = drawn.slices.last().unwrap();
            last.rgba[last.rgba.len() - 4..].to_vec()
        };
        let drawn = render_page(&page, (300., 200.), 1.5, 1.).unwrap();
        assert_eq!(corner(&drawn), [255, 0, 0, 255], "its script ran");
        assert!(page_text(&page).unwrap().contains("made by it"));
        std::fs::write(
            format!("{}:Zone.Identifier", page.display()),
            "[ZoneTransfer]\r\nZoneId=3\r\n",
        )
        .unwrap();
        assert_eq!(page_text(&page).unwrap(), "");
        let drawn = render_page(&page, (300., 200.), 1.5, 1.).unwrap();
        assert!(!drawn.cut);
        assert!(drawn.slices.len() > 1, "a long page comes in slices");
        assert_eq!(drawn.slices[0].width, 450);
        assert_eq!(corner(&drawn), [0, 255, 0, 255], "it doesn't from there");
        let high: u32 = drawn.slices.iter().map(|s| s.height).sum();
        assert!((4500..6000).contains(&high), "{high}");
        std::thread::sleep(Duration::from_millis(500));
        assert!(listener.accept().is_err(), "nothing asked the network");
        // The engine is there for the next one, which is another page.
        std::fs::write(&page, "<body style='margin:0;background:#0000ff'>").unwrap();
        let drawn = render_page(&page, (300., 200.), 1., 1.).unwrap();
        assert_eq!(&drawn.slices[0].rgba[..4], &[0, 0, 255, 255]);
    }
}
