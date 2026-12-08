//! the window: plain win32, with no title bar of its own. the strip our renderer draws along the top is the title
//! bar, and the picture reaches the window's top edge. the system's own frame is kept on the other three sides,
//! where windows 10 and 11 draw it invisible: so resizing, snapping, the shadow and win + arrows all still work.
//! it owns the message loop on the main thread and turns messages into events for the render thread, which never
//! waits on it. dragging or resizing the window therefore never stalls the picture.

use super::instance;
use crate::event::{Button, Event, Key, Mods};
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Mutex;
use windows::core::{w, Result, BOOL, HSTRING, PCWSTR};
use windows::Win32::Foundation::{HANDLE, HGLOBAL, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::Graphics::Dwm::{DwmGetCompositionTimingInfo, DwmGetWindowAttribute, DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_VISIBLE_FRAME_BORDER_THICKNESS, DWMWA_WINDOW_CORNER_PREFERENCE, DWM_TIMING_INFO};
use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, GetStockObject, MonitorFromPoint, MonitorFromWindow, ScreenToClient, BLACK_BRUSH, HBRUSH, HDC, HMONITOR, MONITORINFO, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTOPRIMARY};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, GetDpiForWindow, GetSystemMetricsForDpi, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, GetKeyState, ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_LBUTTON, VK_RBUTTON};
use windows::Win32::UI::Shell::{DragAcceptFiles, DragFinish, DragQueryFileW, HDROP};
use windows::Win32::UI::WindowsAndMessaging::*;

const STYLE: WINDOW_STYLE = WS_OVERLAPPEDWINDOW;
/// one frame per 120 wheel units, so a free-spinning wheel stays exact
const WHEEL_NOTCH: i32 = 120;
/// the pointer left the window (asked for with TrackMouseEvent)
const WM_MOUSELEAVE: u32 = 0x02A3;
/// the picture area is never smaller than this, in the design's pixels
const MIN_CLIENT: (i32, i32) = (640, 360);
/// how far in from the top edge a drag resizes the window, in the design's pixels. the other edges have the
/// system's own invisible border outside the picture
const TOP_GRIP: i32 = 5;

/// the test seam's mark on a pointer message: a bit of the message's first parameter that windows itself never sets
const POSTED: usize = 0x8000;

/// our own messages, posted by the render thread: a new title is waiting in `TITLE`; move the window with the
/// pointer; minimize; maximize or restore
const WM_TITLE: u32 = WM_APP;
const WM_BEGIN_MOVE: u32 = WM_APP + 1;
const WM_MINIMIZE: u32 = WM_APP + 2;
const WM_TOGGLE_MAXIMIZE: u32 = WM_APP + 3;
/// fullscreen: 0 leaves it, 1 fills the display the window is on, 2 fills the next display
const WM_FULLSCREEN: u32 = WM_APP + 4;
/// the pointer over the picture: 1 shown, 0 hidden
const WM_POINTER: u32 = WM_APP + 5;
/// the title the render thread last asked for. one window a process, for now.
static TITLE: Mutex<Option<String>> = Mutex::new(None);
/// exports are running: a close (the strip's button, alt + F4, the taskbar) is asked of the player, not done
static HOLD: AtomicBool = AtomicBool::new(false);

/// while `on`, a close of the window is told to the player (`Event::CloseAsked`) and the window stays: exports run.
pub fn hold_close(on: bool) {
    HOLD.store(on, Ordering::Relaxed);
}

/// what the window procedure needs between messages
struct Shared {
    events: Sender<Event>,
    wheel: i32,
    /// windows has been asked to say when the pointer leaves
    tracking: bool,
    /// the test seam: input is posted to the window, marked as the tests' own, and the real pointer and keyboard
    /// are not listened to
    posted: bool,
    /// where on the screen the pointer was, and where the window, when the button last went down: a drag that moves
    /// the window is measured from these
    grabbed: (POINT, RECT),
    /// the window is following the pointer
    moving: bool,
    /// while fullscreen: where the window was, to put it back
    restore: Option<WINDOWPLACEMENT>,
    /// which pointer shows over the picture area: a `Pointer`, as a number
    pointer: usize,
}

/// a window handle that may cross to the render thread: win32 lets any thread size, title and present to a window.
#[derive(Clone, Copy)]
pub struct Handle(pub HWND);
unsafe impl Send for Handle {}

fn work_area() -> RECT {
    let mut area = RECT::default();
    unsafe {
        let _ = SystemParametersInfoW(SPI_GETWORKAREA, 0, Some(&mut area as *mut RECT as *mut c_void), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
    }
    area
}

/// a size in the design's pixels as the main display's own, where the first window opens: the design's 1180 x 720 is
/// 1770 x 1080 of a display at 150%. a clip's size is its own pixels and is never scaled
pub fn on_display(size: (u32, u32)) -> (u32, u32) {
    let (mut dpi, mut unused) = (96u32, 96u32);
    unsafe {
        let main = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        let _ = GetDpiForMonitor(main, MDT_EFFECTIVE_DPI, &mut dpi, &mut unused);
    }
    scaled(size, dpi)
}

fn scaled((w, h): (u32, u32), dpi: u32) -> (u32, u32) {
    (w * dpi / 96, h * dpi / 96)
}

/// the size of the picture area for a clip: its own size if that fits in 90% of the screen's work area, otherwise
/// fitted to 90%, and never under 640 x 360.
pub fn client_for(video: (usize, usize)) -> (u32, u32) {
    let area = work_area();
    let (max_w, max_h) = ((area.right - area.left) as f64 * 0.9, (area.bottom - area.top) as f64 * 0.9);
    let (vw, vh) = (video.0.max(1) as f64, video.1.max(1) as f64);
    let scale = (max_w / vw).min(max_h / vh).min(1.0);
    (((vw * scale).round() as u32).max(MIN_CLIENT.0 as u32), ((vh * scale).round() as u32).max(MIN_CLIENT.1 as u32))
}

/// the line the system draws round what is seen of a window, in pixels: 1 on windows 11, none before it. the
/// system keeps it just outside the picture area wherever the window has frame, and with no line asked for it drew
/// nothing there: a window behind showed through a pixel's width of ours, on the left, right and bottom. so the
/// line is asked for in black (`create`), and the top, which has no frame, is given this much of it
/// (`frame_without_top`): the line is then outside the picture there too, and covers no row of it.
static EDGE: AtomicI32 = AtomicI32::new(0);

/// measures the line. the system says none for a window not on screen yet: there it is taken as one pixel, which it
/// is at every scale tried, and measured again once the window is shown (`create`).
unsafe fn measure_edge(hwnd: HWND) -> i32 {
    let mut thick = 0u32;
    let known = DwmGetWindowAttribute(hwnd, DWMWA_VISIBLE_FRAME_BORDER_THICKNESS, &mut thick as *mut u32 as *mut c_void, 4).is_ok();
    let edge = if known { (thick as i32).max(1) } else { 0 };
    EDGE.store(edge, Ordering::Relaxed);
    edge
}

/// how much wider and taller than its picture area the window is: the system's frame on the left, right and bottom,
/// and on top the line round the window alone. (left, right, top, bottom)
fn frame() -> (i32, i32, i32, i32) {
    let mut r = RECT::default();
    unsafe {
        let _ = AdjustWindowRectEx(&mut r, STYLE, false, WINDOW_EX_STYLE(0));
    }
    (-r.left, r.right, EDGE.load(Ordering::Relaxed), r.bottom)
}

/// the window's position and size that give `client` pixels of picture, centered on the work area.
fn outer(client: (u32, u32)) -> (i32, i32, i32, i32) {
    let (left, right, top, bottom) = frame();
    let area = work_area();
    let (w, h) = (client.0 as i32 + left + right, client.1 as i32 + top + bottom);
    (area.left + ((area.right - area.left) - w) / 2, (area.top + ((area.bottom - area.top) - h) / 2).max(area.top), w, h)
}

/// the program sees the displays as they are, in their own pixels and scales. first of all: unaware, windows hands
/// it a stand-in at 100%, and the work area and the scale read before the window exists would be that.
pub fn aware() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}

/// the window, black, on screen at once. `client` is the picture area in physical pixels.
pub fn create(client: (u32, u32), events: Sender<Event>) -> Result<Handle> {
    unsafe {
        let inst = GetModuleHandleW(None)?;
        // a second launch finds this window by its class
        let name = HSTRING::from(instance::name());
        let class = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: inst.into(),
            lpszClassName: PCWSTR(name.as_ptr()),
            hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            // the program's icon, the first in the exe (build.rs), for the taskbar and the window switcher. the
            // tests' own programs have none, and get the system's
            hIcon: LoadIconW(Some(inst.into()), PCWSTR(1 as *const u16)).unwrap_or_default(),
            ..Default::default()
        };
        RegisterClassW(&class);
        // a seam for the tests, which drive the pointer with posted messages: windows is then never asked to say
        // when the real pointer leaves, because it would say so at once
        let posted_pointer = std::env::var_os("EYEPIECE_POSTED_POINTER").is_some();
        let (x, y, w, h) = outer(client);
        let hwnd = CreateWindowExW(WINDOW_EX_STYLE(0), &name, w!("eyepiece"), STYLE, x, y, w, h, None, None, Some(inst.into()), None)?;
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(Box::new(Shared { events, wheel: 0, tracking: posted_pointer, posted: posted_pointer, grabbed: (POINT::default(), RECT::default()), moving: false, restore: None, pointer: Pointer::Arrow as usize })) as isize);
        // square corners, and the line round the window black: it lies outside the picture and covers no pixel of
        // it. with no line at all the system left that pixel's width bare (`EDGE`). (windows 11; ignored before it)
        let (square, black) = (1u32, 0u32);
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &square as *const u32 as *const c_void, 4);
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_BORDER_COLOR, &black as *const u32 as *const c_void, 4);
        // the frame was measured before this procedure was listening, and before the line round it was known: have
        // it measured again, our way, for a window the size that gives the picture its pixels
        measure_edge(hwnd);
        let (x, y, w, h) = outer(client);
        let _ = SetWindowPos(hwnd, None, x, y, w, h, SWP_FRAMECHANGED | SWP_NOZORDER | SWP_NOACTIVATE);
        DragAcceptFiles(hwnd, true);
        let _ = ShowWindow(hwnd, SW_SHOW);
        // on screen, the line's thickness is the system's to say: lay the frame out again if it is not the one taken
        let taken = EDGE.load(Ordering::Relaxed);
        if measure_edge(hwnd) != taken {
            let (x, y, w, h) = outer(client);
            let _ = SetWindowPos(hwnd, None, x, y, w, h, SWP_FRAMECHANGED | SWP_NOZORDER | SWP_NOACTIVATE);
        }
        Ok(Handle(hwnd))
    }
}

/// runs the window's messages until it closes. call on the thread that made the window.
pub fn run() {
    unsafe {
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            // turns key presses into typed characters as well, for the few fields that take text
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
}

/// true while the window has its frame: not fullscreen.
unsafe fn framed(hwnd: HWND) -> bool {
    GetWindowLongW(hwnd, GWL_STYLE) as u32 & WS_THICKFRAME.0 != 0
}

/// grows the window so its picture area is at least `client`, centered: for a newly opened clip. the window
/// never shrinks, and a fullscreen or maximized one stays as it is.
pub fn fit(window: Handle, client: (u32, u32)) {
    let now = client_size(window);
    let client = (client.0.max(now.0), client.1.max(now.1));
    let (x, y, w, h) = outer(client);
    unsafe {
        if client == now || !framed(window.0) || IsZoomed(window.0).as_bool() {
            return;
        }
        let _ = SetWindowPos(window.0, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
    }
}

/// physical pixels for one of the design's pixels on the display the window is on: 1 at 100%, 1.5 at 150%.
pub fn scale(window: Handle) -> f32 {
    (unsafe { GetDpiForWindow(window.0) } as f32 / 96.0).max(0.5)
}

pub fn client_size(window: Handle) -> (u32, u32) {
    let mut r = RECT::default();
    unsafe {
        let _ = GetClientRect(window.0, &mut r);
    }
    ((r.right - r.left).max(1) as u32, (r.bottom - r.top).max(1) as u32)
}

fn post(window: Handle, message: u32) {
    post_with(window, message, 0);
}

fn post_with(window: Handle, message: u32, value: usize) {
    unsafe {
        let _ = PostMessageW(Some(window.0), message, WPARAM(value), LPARAM(0));
    }
}

/// asks the window to show a title, without waiting for it: the window's thread takes tens of milliseconds over
/// it, which is a missed refresh or two if the render thread waits. the taskbar and alt-tab show the title.
pub fn set_title(window: Handle, title: &str) {
    *TITLE.lock().unwrap() = Some(title.to_string());
    post(window, WM_TITLE);
}

/// has the window follow the pointer, whose button is down, until the button comes up. the picture keeps playing
/// meanwhile.
pub fn begin_move(window: Handle) {
    post(window, WM_BEGIN_MOVE);
}

/// true while the window is the one in front, which the keys go to, and not minimized. under the test seam the tests
/// are the ones at it, and their posted input reaches a window that cannot be brought in front: it counts as in front
/// unless minimized.
pub fn in_front(window: Handle) -> bool {
    unsafe {
        let shared = GetWindowLongPtrW(window.0, GWLP_USERDATA) as *const Shared;
        let posted = !shared.is_null() && (*shared).posted;
        (posted || GetForegroundWindow() == window.0) && IsWindowVisible(window.0).as_bool() && !IsIconic(window.0).as_bool()
    }
}

pub fn minimize(window: Handle) {
    post(window, WM_MINIMIZE);
}

/// maximizes the window, or puts it back.
pub fn toggle_maximize(window: Handle) {
    post(window, WM_TOGGLE_MAXIMIZE);
}

pub fn close(window: Handle) {
    post(window, WM_CLOSE);
}

/// fills a display with the picture area, or puts the window back as it was. `next_display` fills the display
/// after the one the window is on, whether or not it is fullscreen already.
pub fn set_fullscreen(window: Handle, on: bool, next_display: bool) {
    post_with(window, WM_FULLSCREEN, if !on { 0 } else if next_display { 2 } else { 1 });
}

/// the pointer over the picture area: none (fullscreen with the controls away), the arrow, or one that says what a
/// press would do. in markup mode: the cross draws, the i-beam types, four ways moves marks and a diagonal scales one.
#[derive(Clone, Copy, PartialEq)]
pub enum Pointer {
    Hidden,
    Arrow,
    Cross,
    /// two ways, left and right: on an edge that resizes a part of the browser
    Resize,
    /// four ways: on a panel's header, which drags the panel, or on a mark, which a drag moves
    Move,
    Text,
    /// two ways, diagonally: on a handle of a mark, from upper left to lower right, or from upper right to lower left
    ScaleNwse,
    ScaleNesw,
}

/// room at the strip's left for window buttons the system draws itself: none here, where the strip draws its own.
pub fn buttons_room() -> Option<f32> {
    None
}

/// how round the window's corners are, for what is drawn near them: windows draws its own and the controls keep
/// clear of nothing.
pub fn corner() -> f32 {
    0.0
}

/// shows or hides the system's own window buttons: there are none here.
pub fn show_buttons(_window: Handle, _shown: bool) {}

/// which pointer shows while it is over the picture area.
pub fn show_pointer(window: Handle, pointer: Pointer) {
    post_with(window, WM_POINTER, pointer as usize);
}

/// the system's pointer for a `Pointer` as a number; none for the hidden one.
unsafe fn cursor(pointer: usize) -> Option<HCURSOR> {
    match pointer {
        0 => None,
        2 => LoadCursorW(None, IDC_CROSS).ok(),
        3 => LoadCursorW(None, IDC_SIZEWE).ok(),
        4 => LoadCursorW(None, IDC_SIZEALL).ok(),
        5 => LoadCursorW(None, IDC_IBEAM).ok(),
        6 => LoadCursorW(None, IDC_SIZENWSE).ok(),
        7 => LoadCursorW(None, IDC_SIZENESW).ok(),
        _ => LoadCursorW(None, IDC_ARROW).ok(),
    }
}

/// puts one thing on the clipboard, in one of the system's formats. false when the clipboard could not be had.
fn to_clipboard(format: u32, bytes: &[u8]) -> bool {
    unsafe {
        if OpenClipboard(None).is_err() {
            return false;
        }
        let put = || -> Option<()> {
            EmptyClipboard().ok()?;
            let memory = GlobalAlloc(GMEM_MOVEABLE, bytes.len()).ok()?;
            let at = GlobalLock(memory) as *mut u8;
            if at.is_null() {
                return None;
            }
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), at, bytes.len());
            let _ = GlobalUnlock(memory);
            // the clipboard owns the memory from here
            SetClipboardData(format, Some(HANDLE(memory.0))).ok().map(|_| ())
        };
        let done = put().is_some();
        let _ = CloseClipboard();
        done
    }
}

/// puts text on the clipboard.
pub fn copy_text(text: &str) -> bool {
    const UNICODE_TEXT: u32 = 13;
    let wide: Vec<u8> = text.encode_utf16().chain(std::iter::once(0)).flat_map(u16::to_le_bytes).collect();
    to_clipboard(UNICODE_TEXT, &wide)
}

/// the text on the clipboard, when it holds any: for a field being typed into.
pub fn pasted_text() -> Option<String> {
    const UNICODE_TEXT: u32 = 13;
    unsafe {
        OpenClipboard(None).ok()?;
        let read = || -> Option<String> {
            let held = HGLOBAL(GetClipboardData(UNICODE_TEXT).ok()?.0);
            let at = GlobalLock(held) as *const u16;
            if at.is_null() {
                return None;
            }
            let length = (0..).take_while(|&i| *at.add(i) != 0).count();
            let text = String::from_utf16_lossy(std::slice::from_raw_parts(at, length));
            let _ = GlobalUnlock(held);
            Some(text)
        };
        let text = read();
        let _ = CloseClipboard();
        text
    }
}

/// puts a picture on the clipboard, 8 bits a channel. `pixels` is red, green, blue, alpha, 16 bits each, row by row
/// from the top.
pub fn copy_picture(width: u32, height: u32, pixels: &[u16]) -> bool {
    const DIB: u32 = 8;
    // a 40-byte header, then rows from the bottom up, blue first
    let mut dib = Vec::with_capacity(40 + pixels.len());
    for field in [40, width, height, 1 | 32 << 16, 0, width * height * 4, 0, 0, 0, 0] {
        dib.extend_from_slice(&field.to_le_bytes());
    }
    for row in pixels.chunks_exact(width as usize * 4).rev() {
        for p in row.chunks_exact(4) {
            let narrow = |v: u16| ((v as u32 * 255 + 32767) / 65535) as u8;
            dib.extend_from_slice(&[narrow(p[2]), narrow(p[1]), narrow(p[0]), 255]);
        }
    }
    to_clipboard(DIB, &dib)
}

/// shows a file in explorer, selected in its folder's window.
pub fn reveal(file: &std::path::Path, wake: Sender<Event>) {
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
    use windows::Win32::UI::Shell::{ILCreateFromPathW, ILFree, SHOpenFolderAndSelectItems};
    static BUSY: AtomicBool = AtomicBool::new(false);
    let file = HSTRING::from(file.as_os_str());
    let ask = move || unsafe {
        // the shell wants com on the thread that asks it
        let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        let item = ILCreateFromPathW(&file);
        let shown = !item.is_null() && SHOpenFolderAndSelectItems(item, None, 0).is_ok();
        ILFree(Some(item));
        if com {
            CoUninitialize();
        }
        shown
    };
    asked(ask, std::time::Duration::from_secs(1), &BUSY, wake);
}

/// asks explorer on a thread of its own, as it may take a moment. explorer sat on two presses for half a minute, the
/// window said nothing, and both of its windows came up behind the player (the owner, 2026-12-07): past `patience`
/// the window says it is waiting, and a press meanwhile says so again and asks nothing. an answer that late is asked
/// for once more, as windows lets explorer's window come forward only for a fresh ask, and only while the player is
/// in front. a line in the window says so when explorer could not show the file.
fn asked(ask: impl Fn() -> bool + Send + 'static, patience: std::time::Duration, busy: &'static AtomicBool, wake: Sender<Event>) {
    const WAITING: &str = "waiting for explorer";
    if busy.swap(true, Ordering::AcqRel) {
        let _ = wake.send(Event::Toast(WAITING.into()));
        return;
    }
    std::thread::spawn(move || {
        let (done, answer) = std::sync::mpsc::channel();
        let late = wake.clone();
        std::thread::spawn(move || {
            if answer.recv_timeout(patience).is_err() {
                let _ = late.send(Event::Toast(WAITING.into()));
            }
        });
        let began = std::time::Instant::now();
        let mut shown = ask();
        let _ = done.send(());
        if shown && began.elapsed() > patience {
            shown = ask();
        }
        busy.store(false, Ordering::Release);
        if !shown {
            let _ = wake.send(Event::Toast("explorer could not show the file".into()));
        }
    });
}

/// opens a page in the system's browser, or a file in the program the system gives it, on a thread of its own as
/// `reveal` does; a line in the window says so when it could not. the player itself sends nothing.
pub fn open_url(url: &str, wake: Sender<Event>) {
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
    use windows::Win32::UI::Shell::ShellExecuteW;
    let url = HSTRING::from(url);
    std::thread::spawn(move || unsafe {
        let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        // more than 32 is success
        let opened = ShellExecuteW(None, w!("open"), &url, None, None, SW_SHOWNORMAL).0 as usize > 32;
        if com {
            CoUninitialize();
        }
        if !opened {
            let _ = wake.send(Event::Toast("the system could not open the link".into()));
        }
    });
}

/// the system's folder picker, over the window, for where exports are saved: on a thread of its own as `reveal` is, as
/// it waits for the user. it opens on `from`, the folder chosen before, where there is one; the folder chosen comes
/// back as `Event::Folder`, and cancel says nothing.
pub fn choose_folder(window: Handle, from: Option<std::path::PathBuf>, wake: Sender<Event>) {
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED};
    use windows::Win32::UI::Shell::{FileOpenDialog, IFileOpenDialog, IShellItem, SHCreateItemFromParsingName, FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, SIGDN_FILESYSPATH};
    std::thread::spawn(move || unsafe {
        // the handle whole, which may cross threads, not its window alone
        let window = window;
        let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        let chosen = (|| -> Result<Option<std::path::PathBuf>> {
            let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
            dialog.SetOptions(dialog.GetOptions()? | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM)?;
            dialog.SetTitle(w!("save exports to"))?;
            if let Some(item) = from.and_then(|from| SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(from.as_os_str()), None).ok()) {
                dialog.SetFolder(&item)?;
            }
            // an error here is the user's cancel
            if dialog.Show(Some(window.0)).is_err() {
                return Ok(None);
            }
            let name = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
            let folder = name.to_string();
            CoTaskMemFree(Some(name.0 as *const c_void));
            Ok(folder.ok().map(std::path::PathBuf::from))
        })();
        if com {
            CoUninitialize();
        }
        let _ = wake.send(match chosen {
            Ok(Some(folder)) => Event::Folder(folder),
            Ok(None) => return,
            Err(_) => Event::Toast("the system's folder picker did not open".into()),
        });
    });
}

/// whether the system asks for less motion (windows' "animation effects" turned off): the controls then stand still.
pub fn reduce_motion() -> bool {
    let mut animate = BOOL(1);
    let asked = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&mut animate as *mut BOOL as *mut c_void), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)) };
    asked.is_ok() && !animate.as_bool()
}

/// the mac's menu bar shows these on its sliders; windows has no menu bar.
pub fn levels(_speed: f64, _volume: f32, _zoom: f32) {}

/// the mac's menu bar lists these under open recent; on windows they are in the right-click menu's file section.
pub fn recent(_files: &[std::path::PathBuf]) {}

/// the time of day on the user's clock, as hours and minutes: 14:32.
pub fn clock() -> String {
    let now = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    format!("{:02}:{:02}", now.wHour, now.wMinute)
}

/// the rate the desktop is composed at, in Hz, as the system reports it. 60 if it will not say.
pub fn refresh_rate() -> f64 {
    let mut info = DWM_TIMING_INFO { cbSize: std::mem::size_of::<DWM_TIMING_INFO>() as u32, ..Default::default() };
    let rate = unsafe { DwmGetCompositionTimingInfo(HWND::default(), &mut info) }.ok().map(|_| info.rateRefresh);
    match rate {
        Some(r) if r.uiDenominator > 0 && r.uiNumerator > 0 => r.uiNumerator as f64 / r.uiDenominator as f64,
        _ => 60.0,
    }
}

/// a windows virtual-key code as one of our keys. the number pad's digits and signs count as the top row's.
fn key(vk: u16) -> Option<Key> {
    Some(match vk {
        0x20 => Key::Space,
        0x0d => Key::Enter,
        0x1b => Key::Escape,
        0x08 => Key::Backspace,
        0x2e => Key::Delete,
        0x09 => Key::Tab,
        0x25 => Key::Left,
        0x27 => Key::Right,
        0x26 => Key::Up,
        0x28 => Key::Down,
        0x24 => Key::Home,
        0x23 => Key::End,
        0x21 => Key::PageUp,
        0x22 => Key::PageDown,
        0x74 => Key::F5,
        0xa6 => Key::BrowserBack,
        0xa7 => Key::BrowserForward,
        0x30 | 0x60 => Key::Digit0,
        0x31 | 0x61 => Key::Digit1,
        0x32 | 0x62 => Key::Digit2,
        0xbd | 0x6d => Key::Minus,
        0xbb | 0x6b => Key::Equals,
        0xdb => Key::BracketLeft,
        0xdd => Key::BracketRight,
        0xbc => Key::Comma,
        0xbf => Key::Slash,
        0x41 => Key::A,
        0x43 => Key::C,
        0x44 => Key::D,
        0x45 => Key::E,
        0x46 => Key::F,
        0x47 => Key::G,
        0x48 => Key::H,
        0x49 => Key::I,
        0x4a => Key::J,
        0x4b => Key::K,
        0x4c => Key::L,
        0x4d => Key::M,
        0x4e => Key::N,
        0x4f => Key::O,
        0x50 => Key::P,
        0x51 => Key::Q,
        0x52 => Key::R,
        0x53 => Key::S,
        0x54 => Key::T,
        0x56 => Key::V,
        0x57 => Key::W,
        0x59 => Key::Y,
        0x5a => Key::Z,
        // the keys that only hold or lock (shift, control, alt, the windows keys, caps, num and scroll lock) are no
        // key pressed by themselves
        0x10..=0x12 | 0x14 | 0x5b | 0x5c | 0x90 | 0x91 | 0xa0..=0xa5 => return None,
        _ => Key::Other,
    })
}

/// which of shift, alt and control are held.
unsafe fn mods() -> Mods {
    Mods { shift: GetKeyState(0x10) < 0, alt: GetKeyState(0x12) < 0, ctrl: GetKeyState(0x11) < 0 }
}

/// the two coordinates packed into a message's last parameter
fn xy(lp: LPARAM) -> (i32, i32) {
    ((lp.0 & 0xffff) as i16 as i32, ((lp.0 >> 16) & 0xffff) as i16 as i32)
}

/// the frame, our way: the system's on the left, right and bottom, none on top.
unsafe fn frame_without_top(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let params = lp.0 as *mut NCCALCSIZE_PARAMS;
    let top = (*params).rgrc[0].top;
    DefWindowProcW(hwnd, msg, wp, lp);
    // a maximized window hangs over the screen's edges by its frame, at the top too: keep the picture on screen
    let dpi = GetDpiForWindow(hwnd);
    let overhang = if IsZoomed(hwnd).as_bool() { GetSystemMetricsForDpi(SM_CYSIZEFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi) } else { 0 };
    (*params).rgrc[0].top = top + overhang;
    // the line round the window has its pixel at the top too (`EDGE`). a maximized window has no line in sight
    if framed(hwnd) && !IsZoomed(hwnd).as_bool() {
        (*params).rgrc[0].top += measure_edge(hwnd);
    }
    LRESULT(0)
}

/// which part of the window a point is on. the system knows the left, right and bottom borders; the top edge is
/// ours to give a grip, since the picture starts at it.
unsafe fn hit(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let found = DefWindowProcW(hwnd, msg, wp, lp);
    if found.0 != HTCLIENT as isize || IsZoomed(hwnd).as_bool() || !framed(hwnd) {
        return found;
    }
    let (x, y) = xy(lp);
    let mut window = RECT::default();
    let _ = GetWindowRect(hwnd, &mut window);
    let grip = TOP_GRIP * GetDpiForWindow(hwnd) as i32 / 96;
    if y - window.top >= grip {
        return found;
    }
    let corner = grip * 3;
    LRESULT(if x - window.left < corner {
        HTTOPLEFT
    } else if window.right - x < corner {
        HTTOPRIGHT
    } else {
        HTTOP
    } as isize)
}

/// puts the window where the pointer has carried it since the press.
unsafe fn follow(hwnd: HWND, grabbed: &(POINT, RECT)) {
    let mut now = POINT::default();
    if GetCursorPos(&mut now).is_ok() {
        let _ = SetWindowPos(hwnd, None, grabbed.1.left + now.x - grabbed.0.x, grabbed.1.top + now.y - grabbed.0.y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
    }
}

unsafe extern "system" fn list_display(display: HMONITOR, _: HDC, _: *mut RECT, list: LPARAM) -> BOOL {
    (*(list.0 as *mut Vec<HMONITOR>)).push(display);
    true.into()
}

/// the display after this one, in the system's order; this one when it is the only one.
unsafe fn next_display(current: HMONITOR) -> HMONITOR {
    let mut all: Vec<HMONITOR> = Vec::new();
    let _ = EnumDisplayMonitors(None, None, Some(list_display), LPARAM(&mut all as *mut Vec<HMONITOR> as isize));
    let at = all.iter().position(|d| *d == current).unwrap_or(0);
    all.get((at + 1) % all.len().max(1)).copied().unwrap_or(current)
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // the shape of the window does not wait for the rest of the setup
    match msg {
        WM_NCCALCSIZE if wp.0 != 0 => return frame_without_top(hwnd, msg, wp, lp),
        WM_NCHITTEST => return hit(hwnd, msg, wp, lp),
        WM_GETMINMAXINFO => {
            let (left, right, top, bottom) = frame();
            let scale = GetDpiForWindow(hwnd).max(96) as i32;
            let info = lp.0 as *mut MINMAXINFO;
            (*info).ptMinTrackSize = POINT { x: MIN_CLIENT.0 * scale / 96 + left + right, y: MIN_CLIENT.1 * scale / 96 + top + bottom };
            return LRESULT(0);
        }
        _ => {}
    }
    let shared = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Shared;
    if shared.is_null() {
        return DefWindowProcW(hwnd, msg, wp, lp);
    }
    // the render thread going away first is not an error here: the window is closing too
    let send = |e: Event| {
        let _ = (*shared).events.send(e);
    };
    // under the test seam only the tests' own input counts, or a person moving the real pointer over the window
    // would turn a test's click into a drag. theirs is marked: pointer messages carry `POSTED`, keys and typed
    // characters carry no scan code
    if (*shared).posted {
        let theirs = match msg {
            WM_MOUSEMOVE | WM_MOUSEWHEEL | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_RBUTTONDOWN | WM_RBUTTONUP | WM_MBUTTONDOWN | WM_MBUTTONUP | WM_XBUTTONDOWN => wp.0 & POSTED != 0,
            WM_KEYDOWN | WM_KEYUP | WM_SYSKEYDOWN | WM_CHAR => (lp.0 >> 16) & 0xff == 0,
            _ => true,
        };
        if !theirs {
            return LRESULT(0);
        }
    }
    match msg {
        // shift or control going down or up is no key pressed, but what is held changes: shift keeps a box being
        // drawn square, at once. a posted one says what is held after it in its own low bits, as a posted key does
        WM_KEYDOWN | WM_KEYUP if matches!(wp.0, 0x10 | 0x11) => {
            send(Event::Held(if (*shared).posted { Mods { shift: lp.0 & 1 != 0, alt: lp.0 & 2 != 0, ctrl: lp.0 & 4 != 0 } } else { mods() }));
            LRESULT(0)
        }
        WM_KEYDOWN => {
            if let Some(key) = key(wp.0 as u16) {
                // a posted key says what is held with it in its own low bits
                let mods = if (*shared).posted { Mods { shift: lp.0 & 1 != 0, alt: lp.0 & 2 != 0, ctrl: lp.0 & 4 != 0 } } else { mods() };
                send(Event::Key { key, mods });
            }
            LRESULT(0)
        }
        // a key with alt held arrives this way. ours are taken; the system keeps its own (alt + f4, alt + space)
        WM_SYSKEYDOWN => match key(wp.0 as u16) {
            // (a key the player has no use for stays the system's: alt + f4 among them)
            Some(key) if !matches!(key, Key::Space | Key::Other) => {
                send(Event::Key { key, mods: mods() });
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        },
        // alt pressed and let go with no key between hands the keys to the window's menu, and the next key pressed
        // went there, not to the player (seen in the end-to-end test, round a posted click, as an alt drag of marks
        // has one). nothing here has a menu the keys walk. alt + space still opens the system's menu: that one comes
        // with its key
        WM_SYSCOMMAND if wp.0 & 0xfff0 == SC_KEYMENU as usize && lp.0 == 0 => LRESULT(0),
        WM_CHAR => {
            // a posted key marked as held with control or alt types nothing, as the keyboard's own does not: windows
            // makes the letter of it all the same, and that character carries the key's marks
            let typed = !((*shared).posted && lp.0 & 6 != 0);
            if let Some(c) = char::from_u32(wp.0 as u32).filter(|c| typed && !c.is_control()) {
                send(Event::Char(c));
            }
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let total = (*shared).wheel + ((wp.0 >> 16) & 0xffff) as i16 as i32;
            let notches = total / WHEEL_NOTCH;
            (*shared).wheel = total - notches * WHEEL_NOTCH;
            if notches != 0 {
                // shift and control come with the message itself (MK_SHIFT, MK_CONTROL)
                let mods = Mods { shift: wp.0 & 0x4 != 0, ctrl: wp.0 & 0x8 != 0, alt: GetKeyState(0x12) < 0 };
                let _ = (*shared).events.send(Event::Wheel { notches, mods });
            }
            LRESULT(0)
        }
        // the window is being moved: it goes with the pointer, and the controls hear nothing of it
        WM_MOUSEMOVE if (*shared).moving => {
            follow(hwnd, &(*shared).grabbed);
            LRESULT(0)
        }
        // the pointer was taken from us in the middle of a move (alt + tab, a dialog): the button's release will not
        // come, so the move ends here
        WM_CAPTURECHANGED if (*shared).moving => {
            (*shared).moving = false;
            let mut p = POINT::default();
            let _ = GetCursorPos(&mut p);
            let _ = ScreenToClient(hwnd, &mut p);
            let _ = (*shared).events.send(Event::PointerButton { button: Button::Left, down: false, x: p.x as f32, y: p.y as f32, mods: Mods::default() });
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            if !(*shared).tracking {
                let mut track = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                (*shared).tracking = TrackMouseEvent(&mut track).is_ok();
            }
            let (x, y) = xy(lp);
            let _ = (*shared).events.send(Event::PointerMove { x: x as f32, y: y as f32 });
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            (*shared).tracking = false;
            let _ = (*shared).events.send(Event::PointerLeave);
            LRESULT(0)
        }
        // the mouse's side buttons press the keyboard's back and forward keys
        WM_XBUTTONDOWN => {
            send(Event::Key { key: if (wp.0 >> 16) & 0xffff == 1 { Key::BrowserBack } else { Key::BrowserForward }, mods: Mods::default() });
            LRESULT(1)
        }
        WM_LBUTTONDOWN | WM_LBUTTONUP | WM_RBUTTONDOWN | WM_RBUTTONUP | WM_MBUTTONDOWN | WM_MBUTTONUP => {
            let (button, down) = match msg {
                WM_LBUTTONDOWN => (Button::Left, true),
                WM_LBUTTONUP => (Button::Left, false),
                WM_RBUTTONDOWN => (Button::Right, true),
                WM_RBUTTONUP => (Button::Right, false),
                WM_MBUTTONDOWN => (Button::Middle, true),
                _ => (Button::Middle, false),
            };
            // a drag that leaves the window keeps reporting to it until the button comes up
            if button == Button::Left {
                if down {
                    let _ = GetCursorPos(&mut (*shared).grabbed.0);
                    let _ = GetWindowRect(hwnd, &mut (*shared).grabbed.1);
                    SetCapture(hwnd);
                } else {
                    (*shared).moving = false;
                    let _ = ReleaseCapture();
                }
            }
            let (x, y) = xy(lp);
            // shift and control come with the message itself (MK_SHIFT, MK_CONTROL), as the wheel's do
            let mods = Mods { shift: wp.0 & 0x4 != 0, ctrl: wp.0 & 0x8 != 0, alt: GetKeyState(0x12) < 0 };
            let _ = (*shared).events.send(Event::PointerButton { button, down, x: x as f32, y: y as f32, mods });
            LRESULT(0)
        }
        // the move is our own, not the system's: started this way (from a point that is no title bar, a moment after
        // the press) the system's move sometimes did not start at all, and sometimes left the window a few pixels
        // off the pointer. ours is measured from the press, so the window moves with the very point that was grabbed
        WM_BEGIN_MOVE => {
            // only while the button is really still down: a quick flick may have ended before this arrives
            let primary = if GetSystemMetrics(SM_SWAPBUTTON) != 0 { VK_RBUTTON } else { VK_LBUTTON };
            if GetAsyncKeyState(primary.0 as i32) < 0 {
                if IsZoomed(hwnd).as_bool() {
                    // a maximized window is put back to its own size first, with the pointer as far across it and as
                    // far down it as it was, as a title bar does
                    let (at, was) = (*shared).grabbed;
                    let across = (at.x - was.left) as f32 / (was.right - was.left).max(1) as f32;
                    let down = (at.y - was.top) as f32 / (was.bottom - was.top).max(1) as f32;
                    let _ = ShowWindow(hwnd, SW_RESTORE);
                    let mut now = RECT::default();
                    let _ = GetWindowRect(hwnd, &mut now);
                    let (w, h) = (now.right - now.left, now.bottom - now.top);
                    let (left, top) = (at.x - (across * w as f32) as i32, at.y - (down * h as f32) as i32);
                    (*shared).grabbed.1 = RECT { left, top, right: left + w, bottom: top + h };
                }
                (*shared).moving = true;
                follow(hwnd, &(*shared).grabbed);
            }
            LRESULT(0)
        }
        WM_MINIMIZE => {
            let _ = ShowWindow(hwnd, SW_MINIMIZE);
            LRESULT(0)
        }
        WM_TOGGLE_MAXIMIZE => {
            let _ = ShowWindow(hwnd, if IsZoomed(hwnd).as_bool() { SW_RESTORE } else { SW_MAXIMIZE });
            LRESULT(0)
        }
        WM_FULLSCREEN if wp.0 == 0 => {
            if let Some(placement) = (*shared).restore.take() {
                SetWindowLongW(hwnd, GWL_STYLE, (STYLE | WS_VISIBLE).0 as i32);
                let _ = SetWindowPlacement(hwnd, &placement);
                let _ = SetWindowPos(hwnd, None, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED);
            }
            LRESULT(0)
        }
        WM_FULLSCREEN => {
            let mut display = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
            if wp.0 == 2 {
                display = next_display(display);
            }
            let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
            if GetMonitorInfoW(display, &mut info).as_bool() {
                if (*shared).restore.is_none() {
                    let mut placement = WINDOWPLACEMENT { length: std::mem::size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
                    let _ = GetWindowPlacement(hwnd, &mut placement);
                    (*shared).restore = Some(placement);
                    // no frame at all: the picture area is the whole display
                    SetWindowLongW(hwnd, GWL_STYLE, (WS_POPUP | WS_VISIBLE).0 as i32);
                }
                let r = info.rcMonitor;
                let _ = SetWindowPos(hwnd, Some(HWND_TOP), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_FRAMECHANGED | SWP_NOOWNERZORDER);
            }
            LRESULT(0)
        }
        WM_POINTER => {
            (*shared).pointer = wp.0;
            // at once, not at the pointer's next move
            SetCursor(cursor(wp.0));
            LRESULT(0)
        }
        // windows asks which pointer to show whenever it moves over the window
        WM_SETCURSOR if (*shared).pointer != Pointer::Arrow as usize && (lp.0 & 0xffff) as u32 == HTCLIENT => {
            SetCursor(cursor((*shared).pointer));
            LRESULT(1)
        }
        WM_DPICHANGED => {
            send(Event::Scale(((wp.0 >> 16) & 0xffff) as f32 / 96.0));
            // windows suggests where the window should sit at the new scale
            let r = &*(lp.0 as *const RECT);
            let _ = SetWindowPos(hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
            LRESULT(0)
        }
        // the window coming in front or going behind: the render thread looks again at whether it keeps the card awake
        WM_ACTIVATE => {
            send(Event::Wake);
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        WM_SIZE => {
            let (w, h) = ((lp.0 & 0xffff) as u32, ((lp.0 >> 16) & 0xffff) as u32);
            // a minimized window reports 0 x 0: nothing to draw into
            if w > 0 && h > 0 {
                send(Event::Resize { w, h });
            }
            LRESULT(0)
        }
        WM_DROPFILES => {
            let drop = HDROP(wp.0 as *mut c_void);
            let mut name = [0u16; 1024];
            let len = DragQueryFileW(drop, 0, Some(&mut name)) as usize;
            DragFinish(drop);
            if len > 0 {
                send(Event::Open(String::from_utf16_lossy(&name[..len])));
            }
            LRESULT(0)
        }
        // a second launch handing over its file, or asking only for the window (instance.rs)
        WM_COPYDATA => match (lp.0 as *const COPYDATASTRUCT).as_ref().and_then(|data| instance::received(data)) {
            Some(path) => {
                if !path.is_empty() {
                    send(Event::Open(path));
                }
                if IsIconic(hwnd).as_bool() {
                    let _ = ShowWindow(hwnd, SW_RESTORE);
                }
                let _ = SetForegroundWindow(hwnd);
                LRESULT(1)
            }
            None => DefWindowProcW(hwnd, msg, wp, lp),
        },
        WM_TITLE => {
            if let Some(title) = TITLE.lock().unwrap().take() {
                let wide: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
                let _ = SetWindowTextW(hwnd, PCWSTR(wide.as_ptr()));
            }
            LRESULT(0)
        }
        // the picture is drawn by the render thread; erasing here would flash black between frames
        WM_ERASEBKGND => LRESULT(1),
        // exports running hold a close: the player asks first, in a window brought back from the taskbar so the ask is
        // seen. a log-off does not come this way
        WM_CLOSE if HOLD.load(Ordering::Relaxed) => {
            if IsIconic(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_RESTORE);
            }
            send(Event::CloseAsked);
            LRESULT(0)
        }
        WM_DESTROY => {
            send(Event::Close);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            drop(Box::from_raw(shared));
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// the first window's size is the design's, in the display's own pixels: on a display at 150% it is not two thirds
    /// of the design (the e2e at the owner's scale, 2026-11-27)
    #[test]
    fn a_design_size_is_scaled_to_the_display() {
        assert_eq!([scaled((1180, 720), 96), scaled((1180, 720), 144), scaled((1180, 720), 120)], [(1180, 720), (1770, 1080), (1475, 900)]);
    }

    /// what the window was told within a moment of explorer being asked, and how often it was asked. `takes` is how
    /// long each ask takes to answer, `shows` what it answers
    fn ask_explorer(busy: &'static AtomicBool, takes: u64, shows: bool) -> (Vec<String>, usize) {
        use std::sync::atomic::AtomicUsize;
        use std::sync::Arc;
        use std::time::Duration;
        let (wake, said) = std::sync::mpsc::channel();
        let asks = Arc::new(AtomicUsize::new(0));
        let count = asks.clone();
        let ask = move || {
            count.fetch_add(1, Ordering::SeqCst);
            std::thread::sleep(Duration::from_millis(takes));
            shows
        };
        asked(ask, Duration::from_millis(100), busy, wake);
        let mut heard = Vec::new();
        while let Ok(Event::Toast(line)) = said.recv_timeout(Duration::from_millis(takes * 3 + 300)) {
            heard.push(line);
        }
        (heard, asks.load(Ordering::SeqCst))
    }

    /// explorer sat on two presses of reveal for half a minute, the window said nothing, and both of its windows came
    /// up behind the player (the owner, 2026-12-07). a slow answer is said, and asked for once more when it comes, as
    /// only a fresh ask may bring explorer's window forward
    #[test]
    fn a_slow_explorer_is_said_and_asked_again() {
        static BUSY: AtomicBool = AtomicBool::new(false);
        assert_eq!(ask_explorer(&BUSY, 250, true), (vec!["waiting for explorer".to_string()], 2));
        assert!(!BUSY.load(Ordering::SeqCst), "the wait is over");
    }

    /// an answer in good time says nothing and is asked for once
    #[test]
    fn a_prompt_explorer_says_nothing() {
        static BUSY: AtomicBool = AtomicBool::new(false);
        assert_eq!(ask_explorer(&BUSY, 0, true), (vec![], 1));
    }

    /// a press while explorer has not answered asks nothing more, and says why nothing came of it
    #[test]
    fn a_press_while_explorer_is_asked_waits() {
        static BUSY: AtomicBool = AtomicBool::new(true);
        assert_eq!(ask_explorer(&BUSY, 0, true), (vec!["waiting for explorer".to_string()], 0));
    }

    /// a no is said, late or not, and is not asked for again
    #[test]
    fn an_explorer_that_cannot_show_the_file_says_so() {
        static BUSY: AtomicBool = AtomicBool::new(false);
        assert_eq!(ask_explorer(&BUSY, 0, false), (vec!["explorer could not show the file".to_string()], 1));
        static SLOW: AtomicBool = AtomicBool::new(false);
        assert_eq!(ask_explorer(&SLOW, 250, false), (vec!["waiting for explorer".to_string(), "explorer could not show the file".to_string()], 1));
    }
}
