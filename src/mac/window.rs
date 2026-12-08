//! the window: appkit, with no title bar. it is borderless with square corners, so no pixel of the picture is covered,
//! and keeps the system's shadow and its edges that resize. the strip our renderer draws along the top is the title bar.
//! it owns the event loop on the main thread and turns events into ours for the render thread, which never waits on
//! it; what the render thread asks of the window is done on the main thread, a moment later.

use crate::event::{Button, Event, Key, Mods};
use crate::ui::keys::{self, BarRow, Chosen, Slider};
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::runtime::AnyObject;
use objc2::{define_class, msg_send, sel, DefinedClass, MainThreadMarker, MainThreadOnly, Message};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSApplicationDelegate, NSApplicationPresentationOptions, NSApplicationTerminateReply, NSBackingStoreType, NSColor, NSCursor, NSDragOperation, NSDraggingInfo, NSEvent,
    NSEventMask, NSEventModifierFlags, NSEventType, NSPasteboard, NSPasteboardTypeFileURL, NSPasteboardTypePNG, NSPasteboardTypeString, NSScreen, NSTrackingArea, NSTrackingAreaOptions, NSView, NSWindow, NSWindowDelegate,
    NSAutoresizingMaskOptions, NSButton, NSImage, NSMenu, NSMenuDelegate, NSMenuItem, NSSlider, NSTextField, NSWindowButton, NSWindowOcclusionState, NSWindowStyleMask, NSWorkspace,
};
use objc2_core_foundation::CGSize;
use objc2_foundation::{NSArray, NSCalendar, NSCalendarUnit, NSData, NSDate, NSDefaultRunLoopMode, NSNotification, NSObject, NSObjectProtocol, NSOperationQueue, NSPoint, NSRect, NSSize, NSString, NSURL};
use objc2_metal::MTLCreateSystemDefaultDevice;
use objc2_quartz_core::CAMetalLayer;
use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Mutex;

/// the picture area is never smaller than this, in the design's pixels (appkit's points)
const MIN_CLIENT: (f64, f64) = (640.0, 360.0);
/// how far two fingers on the trackpad move for one notch of a wheel, in points
const NOTCH: f64 = 12.0;

/// where the window's events go. one window a process.
static EVENTS: Mutex<Option<Sender<Event>>> = Mutex::new(None);
/// set when the window has closed: the event loop ends
static CLOSED: AtomicBool = AtomicBool::new(false);
/// exports are running: a close (the red button, command + Q, quit from the dock) is asked of the player, not done
static HOLD: AtomicBool = AtomicBool::new(false);

/// while `on`, a close of the window is told to the player (`Event::CloseAsked`) and the window stays: exports run.
pub fn hold_close(on: bool) {
    HOLD.store(on, Ordering::Relaxed);
}
/// what the render thread reads without asking the main thread: the picture area in physical pixels, physical pixels
/// for one point (as the bits of an f32), and 90% of the main display's free area in physical pixels
static CLIENT: (AtomicU32, AtomicU32) = (AtomicU32::new(1), AtomicU32::new(1));
static SCALE: AtomicU32 = AtomicU32::new(0);
static ROOM: (AtomicU32, AtomicU32) = (AtomicU32::new(1920), AtomicU32::new(1080));
/// whether any of the window can be seen, as the system last said: one that cannot has no frame to wait for
static VISIBLE: AtomicBool = AtomicBool::new(true);
/// the refresh rate of the display the window is on, as the bits of an f32; 0 until it is known
static HZ: AtomicU32 = AtomicU32::new(0);
/// the system asks for less motion, as it said when the window was made
static STILL: AtomicBool = AtomicBool::new(false);

thread_local! {
    /// the window and its view, on the main thread. what changes between events is the view's own (`ViewState`)
    static WINDOW: RefCell<Option<(Retained<NSWindow>, Retained<PictureView>)>> = const { RefCell::new(None) };
    /// what each row of the menu bar does, by its tag
    static ROWS: RefCell<Vec<Chosen>> = const { RefCell::new(Vec::new()) };
    /// the menu bar's sliders, by their tag, each with the words beside it
    static SLIDERS: RefCell<Vec<(Slider, Retained<NSSlider>, Retained<NSTextField>)>> = const { RefCell::new(Vec::new()) };
    /// open recent's menu, and the files it lists now, by their tag
    static RECENT_MENU: RefCell<Option<Retained<NSMenu>>> = const { RefCell::new(None) };
    static RECENT_LISTED: RefCell<Vec<std::path::PathBuf>> = const { RefCell::new(Vec::new()) };
}

/// how round the system makes a window's corners, in points, as f32 bits (`system_corner`); and whether the window
/// fills a display, where it is square
static CORNER: AtomicU32 = AtomicU32::new(0);
static FULL: AtomicBool = AtomicBool::new(false);

/// how round the window's corners are now, in points: the system's own rounding, or none while it fills a display.
/// any thread.
pub fn corner() -> f32 {
    if FULL.load(Ordering::Relaxed) {
        0.0
    } else {
        f32::from_bits(CORNER.load(Ordering::Relaxed))
    }
}

/// how round the system draws a window with a title bar, which a window with none is not: asked of one made for the
/// purpose and never shown (16 on macos 26). appkit has no public word for it; 10, the rounding before macos 26, if
/// it will not say.
fn system_corner(mtm: MainThreadMarker) -> f64 {
    let titled = NSWindowStyleMask::Titled | NSWindowStyleMask::Closable | NSWindowStyleMask::Miniaturizable | NSWindowStyleMask::Resizable;
    let probe: Retained<NSWindow> = unsafe { msg_send![NSWindow::alloc(mtm), initWithContentRect: NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(400.0, 300.0)), styleMask: titled, backing: NSBackingStoreType::Buffered, defer: true] };
    unsafe { probe.setReleasedWhenClosed(false) };
    if probe.respondsToSelector(sel!(_cornerRadius)) {
        let radius: f64 = unsafe { msg_send![&*probe, _cornerRadius] };
        if radius.is_finite() && (0.0..=64.0).contains(&radius) {
            return radius;
        }
    }
    10.0
}

/// rounds the window's picture area as the system rounds a window, or squares it while it fills a display.
fn round(view: &PictureView, on: bool) {
    FULL.store(!on, Ordering::Relaxed);
    if let Some(layer) = view.layer() {
        layer.setCornerRadius(if on { f64::from(corner()) } else { 0.0 });
        layer.setMasksToBounds(true);
        layer.setCornerCurve(unsafe { objc2_quartz_core::kCACornerCurveContinuous });
    }
    if let Some(window) = view.window() {
        window.invalidateShadow();
    }
}

/// the window's metal layer, which may cross to the render thread: a layer is drawn into from any thread.
#[derive(Clone, Copy)]
pub struct Handle(pub *const CAMetalLayer);
unsafe impl Send for Handle {}

// the render thread going away first is not an error here: the window is closing too
fn send(event: Event) {
    if let Some(events) = EVENTS.lock().unwrap().as_ref() {
        let _ = events.send(event);
    }
}

/// does `work` on the main thread, a moment later, with the window and its view. nothing of ours is borrowed
/// meanwhile: appkit calls back into the view from inside its own calls.
fn on_main(work: impl FnOnce(&NSWindow, &PictureView, MainThreadMarker) + Send + 'static) {
    let work = Cell::new(Some(work));
    let block = block2::RcBlock::new(move || {
        let (Some(work), Some(mtm)) = (work.take(), MainThreadMarker::new()) else { return };
        if let Some((window, view)) = WINDOW.with_borrow(|window| window.clone()) {
            work(&window, &view, mtm);
        }
    });
    unsafe { NSOperationQueue::mainQueue().addOperationWithBlock(&block) };
}

pub struct ViewState {
    /// what is left of the trackpad's travel after the notches sent
    wheel: Cell<f64>,
    /// the press a move of the window starts from
    pressed: RefCell<Option<Retained<NSEvent>>>,
    /// while fullscreen: where the window was, to put it back
    restore: Cell<Option<NSRect>>,
    pointer: Cell<Pointer>,
    /// the system's close, minimize and zoom buttons, in a view of their own over the strip's left end
    buttons: RefCell<Option<Retained<Buttons>>>,
}

/// where the system's buttons sit in the strip, in points from the window's top left: the first one's corner, the
/// step from one to the next, and the room the strip keeps for the three
const BUTTONS_AT: (f64, f64) = (12.0, 8.0);
const BUTTONS_STEP: f64 = 20.0;
const BUTTONS_ROOM: f32 = 78.0;

define_class!(
    // SAFETY: NSView asks nothing of its subclasses, and this one is made and used on the main thread only
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "EyepieceButtons"]
    #[ivars = Cell<bool>]
    /// holds the system's window buttons, which the window, having no title bar, has no place for. true while the
    /// pointer is among them.
    struct Buttons;

    impl Buttons {
        // the buttons ask the view they sit in whether the pointer is among them, and show their marks while it is
        #[unsafe(method(_mouseInGroup:))]
        fn mouse_in_group(&self, _button: &NSButton) -> bool {
            self.ivars().get()
        }

        #[unsafe(method(mouseEntered:))]
        fn mouse_entered(&self, _event: &NSEvent) {
            self.among(true);
        }

        #[unsafe(method(mouseExited:))]
        fn mouse_exited(&self, _event: &NSEvent) {
            self.among(false);
        }

        #[unsafe(method(closePressed:))]
        fn close_pressed(&self, _button: &NSButton) {
            close(Handle(std::ptr::null()));
        }

        #[unsafe(method(minimizePressed:))]
        fn minimize_pressed(&self, _button: &NSButton) {
            if let Some(window) = self.window() {
                window.miniaturize(None);
            }
        }

        // in fullscreen it leaves fullscreen, which is what putting the window back means there: what P does
        #[unsafe(method(zoomPressed:))]
        fn zoom_pressed(&self, _button: &NSButton) {
            let full = WINDOW.with_borrow(|window| window.as_ref().is_some_and(|(_, view)| view.ivars().restore.get().is_some()));
            if full {
                send(Event::Key { key: Key::P, mods: Mods::default() });
            } else if let Some(window) = self.window() {
                window.zoom(None);
            }
        }
    }
);

impl Buttons {
    fn among(&self, over: bool) {
        self.ivars().set(over);
        for button in self.subviews().iter() {
            button.setNeedsDisplay(true);
        }
    }

    /// the three buttons in a view just their size, hidden until the strip comes up.
    fn new(mtm: MainThreadMarker) -> Retained<Buttons> {
        let size = NSSize::new(2.0 * BUTTONS_STEP + 14.0, 16.0);
        let holder = Buttons::alloc(mtm).set_ivars(Cell::new(false));
        let holder: Retained<Buttons> = unsafe { msg_send![super(holder), initWithFrame: NSRect::new(NSPoint::new(0.0, 0.0), size)] };
        let titled = NSWindowStyleMask::Titled | NSWindowStyleMask::Closable | NSWindowStyleMask::Miniaturizable | NSWindowStyleMask::Resizable;
        let made = [(NSWindowButton::CloseButton, sel!(closePressed:)), (NSWindowButton::MiniaturizeButton, sel!(minimizePressed:)), (NSWindowButton::ZoomButton, sel!(zoomPressed:))];
        for (i, (kind, pressed)) in made.into_iter().enumerate() {
            let Some(button) = NSWindow::standardWindowButton_forStyleMask(kind, titled, mtm) else { continue };
            button.setFrameOrigin(NSPoint::new(i as f64 * BUTTONS_STEP, 0.0));
            let target: &AnyObject = &holder;
            unsafe {
                button.setTarget(Some(target));
                button.setAction(Some(pressed));
            }
            holder.addSubview(&button);
        }
        let tracking = NSTrackingAreaOptions::MouseEnteredAndExited | NSTrackingAreaOptions::ActiveAlways | NSTrackingAreaOptions::InVisibleRect;
        let area = unsafe { NSTrackingArea::initWithRect_options_owner_userInfo(mtm.alloc(), holder.bounds(), tracking, Some(&holder), None) };
        holder.addTrackingArea(&area);
        holder.setHidden(true);
        holder
    }

    /// puts the buttons over the strip's left end: in the window's frame view, above the picture, held to its top
    /// left corner. again after the window's style changed, in case it made itself a new frame view.
    fn place(&self, window: &NSWindow) {
        let Some(frame) = window.contentView().and_then(|picture| unsafe { picture.superview() }) else { return };
        if unsafe { self.superview() }.as_deref() != Some(&*frame) {
            frame.addSubview(self);
        }
        // the frame view counts from its bottom
        self.setFrameOrigin(NSPoint::new(BUTTONS_AT.0, frame.bounds().size.height - BUTTONS_AT.1 - self.frame().size.height));
        self.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMaxXMargin | NSAutoresizingMaskOptions::ViewMinYMargin);
    }
}

define_class!(
    // SAFETY: the superclass has no subclassing requirements we break, and the class is only used on the main thread
    #[unsafe(super(NSWindow))]
    #[thread_kind = MainThreadOnly]
    #[name = "EyepieceWindow"]
    struct Frame;

    // a window without a title bar takes no keys unless it says it does
    impl Frame {
        #[unsafe(method(canBecomeKeyWindow))]
        fn can_become_key(&self) -> bool {
            true
        }

        #[unsafe(method(canBecomeMainWindow))]
        fn can_become_main(&self) -> bool {
            true
        }
    }
);

define_class!(
    // SAFETY: as above; it keeps nothing
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "EyepieceDelegate"]
    struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}

    unsafe impl NSApplicationDelegate for Delegate {
        // quit from the dock, a logout or a restart: the window closes its own way, so what is kept between runs is
        // saved, and the program then ends by itself a moment later
        #[unsafe(method(applicationShouldTerminate:))]
        fn should_terminate(&self, _app: &NSApplication) -> NSApplicationTerminateReply {
            close(Handle(std::ptr::null()));
            NSApplicationTerminateReply::TerminateCancel
        }

        // finder's open with, a double click or a drop on the dock's icon come here, not on the command line, at launch
        // and to a player already open alike: each opens as a later launch's file does
        #[unsafe(method(application:openURLs:))]
        fn open_urls(&self, _app: &NSApplication, urls: &NSArray<NSURL>) {
            for path in paths(urls) {
                handed(path);
            }
        }
    }

    unsafe impl NSMenuDelegate for Delegate {
        // a menu with a slider is opening: the slider goes to where its number is now
        #[unsafe(method(menuWillOpen:))]
        fn menu_will_open(&self, menu: &NSMenu) {
            if RECENT_MENU.with_borrow(|recent| recent.as_deref().is_some_and(|recent| std::ptr::eq(recent, menu))) {
                let target: &AnyObject = self.as_ref();
                return list_recent(self.mtm(), menu, target);
            }
            SLIDERS.with_borrow(|sliders| {
                for (slider, bar, said) in sliders {
                    let now = level(*slider);
                    bar.setDoubleValue(slider.place(now));
                    said.setStringValue(&NSString::from_str(&slider.said(now)));
                }
            });
        }
    }

    impl Delegate {
        // a file of open recent: it opens as a file dropped on the window does
        #[unsafe(method(recentPicked:))]
        fn recent_picked(&self, item: &NSMenuItem) {
            if let Some(file) = RECENT_LISTED.with_borrow(|files| files.get(item.tag() as usize).cloned()) {
                send(Event::Open(file.to_string_lossy().into_owned()));
            }
        }

        // a slider of the menu bar moved: what it sets is done as the right-click menu's rows are
        #[unsafe(method(sliderMoved:))]
        fn slider_moved(&self, bar: &NSSlider) {
            let moved = SLIDERS.with_borrow(|sliders| {
                let (slider, _, said) = sliders.get(bar.tag() as usize)?;
                let to = slider.level(bar.doubleValue());
                said.setStringValue(&NSString::from_str(&slider.said(to)));
                Some(slider.chosen(to))
            });
            if let Some(does) = moved {
                send(Event::Unkeyed(does));
            }
        }

        // a row of the menu bar: by its command key, as that key does in the view; by a click, as its row in the
        // right-click menu does
        #[unsafe(method(menuPicked:))]
        fn menu_picked(&self, item: &NSMenuItem) {
            let key = NSApplication::sharedApplication(self.mtm()).currentEvent().filter(|event| event.r#type() == NSEventType::KeyDown && event.modifierFlags().contains(NSEventModifierFlags::Command));
            if let Some(event) = key {
                return typed(&event);
            }
            match ROWS.with_borrow(|rows| rows.get(item.tag() as usize).copied()) {
                Some(Chosen::Key(key, mods)) => send(Event::Key { key, mods }),
                Some(Chosen::Unkeyed(does)) => send(Event::Unkeyed(does)),
                // open recent's files have their own action (`recentPicked:`)
                Some(Chosen::Recent(_)) | None => {}
            }
        }
    }

    unsafe impl NSWindowDelegate for Delegate {
        #[unsafe(method(windowDidChangeOcclusionState:))]
        fn occlusion_changed(&self, _notification: &NSNotification) {
            watched();
        }

        #[unsafe(method(windowDidChangeScreen:))]
        fn screen_changed(&self, _notification: &NSNotification) {
            watched();
        }
    }
);

/// takes whether the window can be seen and its display's refresh rate, for the render thread to read.
fn watch(window: &NSWindow) {
    VISIBLE.store(window.occlusionState().contains(NSWindowOcclusionState::Visible), Ordering::Relaxed);
    if let Some(screen) = window.screen() {
        HZ.store((screen.maximumFramesPerSecond() as f32).to_bits(), Ordering::Relaxed);
    }
}

fn watched() {
    if let Some((window, _)) = WINDOW.with_borrow(|window| window.clone()) {
        watch(&window);
    }
}

/// true while any of the window can be seen.
pub fn visible() -> bool {
    VISIBLE.load(Ordering::Relaxed)
}

define_class!(
    // SAFETY: as above
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "EyepiecePicture"]
    #[ivars = ViewState]
    pub struct PictureView;

    impl PictureView {
        #[unsafe(method(acceptsFirstResponder))]
        fn accepts_first_responder(&self) -> bool {
            true
        }

        // the first click on a window that is not in front is a click, not only a wake
        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _event: Option<&NSEvent>) -> bool {
            true
        }

        // from the top left, as the picture is addressed
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            self.ivars().pressed.replace(Some(event.retain()));
            self.button(event, Button::Left, true);
        }

        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, event: &NSEvent) {
            self.ivars().pressed.replace(None);
            self.button(event, Button::Left, false);
        }

        #[unsafe(method(rightMouseDown:))]
        fn right_down(&self, event: &NSEvent) {
            self.button(event, Button::Right, true);
        }

        #[unsafe(method(rightMouseUp:))]
        fn right_up(&self, event: &NSEvent) {
            self.button(event, Button::Right, false);
        }

        #[unsafe(method(otherMouseDown:))]
        fn other_down(&self, event: &NSEvent) {
            self.button(event, Button::Middle, true);
        }

        #[unsafe(method(otherMouseUp:))]
        fn other_up(&self, event: &NSEvent) {
            self.button(event, Button::Middle, false);
        }

        #[unsafe(method(mouseMoved:))]
        fn mouse_moved(&self, event: &NSEvent) {
            self.moved(event);
        }

        // a drag that leaves the window keeps reporting to it until the button comes up
        #[unsafe(method(mouseDragged:))]
        fn mouse_dragged(&self, event: &NSEvent) {
            self.moved(event);
        }

        #[unsafe(method(rightMouseDragged:))]
        fn right_dragged(&self, event: &NSEvent) {
            self.moved(event);
        }

        #[unsafe(method(mouseExited:))]
        fn mouse_exited(&self, _event: &NSEvent) {
            send(Event::PointerLeave);
        }

        #[unsafe(method(scrollWheel:))]
        fn scroll_wheel(&self, event: &NSEvent) {
            // the coasting after the fingers lift is not the user's: a frame is stepped to, not thrown at
            if !event.momentumPhase().is_empty() {
                return;
            }
            // with shift held the system turns a mouse's wheel sideways
            let held = mods(event);
            let moved = if held.shift && event.scrollingDeltaY() == 0.0 { event.scrollingDeltaX() } else { event.scrollingDeltaY() };
            // a mouse's wheel counts in lines, one a notch; a trackpad in points, which are gathered into notches
            let total = self.ivars().wheel.get() + if event.hasPreciseScrollingDeltas() { moved / NOTCH } else { moved };
            let notches = total.trunc();
            self.ivars().wheel.set(total - notches);
            if notches != 0.0 {
                send(Event::Wheel { notches: notches as i32, mods: held });
            }
        }

        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            typed(event);
        }

        // a key without command is the view's, never the menu bar's: the bar's menu would flash at each step, and a
        // field being typed into would lose the letter
        #[unsafe(method(performKeyEquivalent:))]
        fn perform_key_equivalent(&self, event: &NSEvent) -> objc2::runtime::Bool {
            if event.r#type() != NSEventType::KeyDown || event.modifierFlags().contains(NSEventModifierFlags::Command) {
                return objc2::runtime::Bool::NO;
            }
            typed(event);
            objc2::runtime::Bool::YES
        }

        // shift, option, control or command went down or came up: shift keeps a box being drawn square, at once
        #[unsafe(method(flagsChanged:))]
        fn flags_changed(&self, event: &NSEvent) {
            send(Event::Held(mods(event)));
        }

        #[unsafe(method(setFrameSize:))]
        fn set_frame_size(&self, size: NSSize) {
            let _: () = unsafe { msg_send![super(self), setFrameSize: size] };
            self.measured();
        }

        // the window moved to a display with another scale
        #[unsafe(method(viewDidChangeBackingProperties))]
        fn backing_changed(&self) {
            let _: () = unsafe { msg_send![super(self), viewDidChangeBackingProperties] };
            let was = f32::from_bits(SCALE.load(Ordering::Relaxed));
            self.measured();
            let now = f32::from_bits(SCALE.load(Ordering::Relaxed));
            if now != was {
                send(Event::Scale(now));
            }
        }

        // which pointer shows over the picture: appkit asks whenever it might have changed
        #[unsafe(method(resetCursorRects))]
        fn reset_cursor_rects(&self) {
            let cursor = match self.ivars().pointer.get() {
                Pointer::Cross => NSCursor::crosshairCursor(),
                Pointer::Resize => NSCursor::resizeLeftRightCursor(),
                Pointer::Move => NSCursor::openHandCursor(),
                Pointer::Text => NSCursor::IBeamCursor(),
                _ => NSCursor::arrowCursor(),
            };
            self.addCursorRect_cursor(self.bounds(), &cursor);
        }

        // a file dragged over the window may be dropped on it
        #[unsafe(method(draggingEntered:))]
        fn dragging_entered(&self, _sender: &objc2::runtime::ProtocolObject<dyn NSDraggingInfo>) -> NSDragOperation {
            NSDragOperation::Copy
        }

        #[unsafe(method(performDragOperation:))]
        fn perform_drag(&self, sender: &objc2::runtime::ProtocolObject<dyn NSDraggingInfo>) -> bool {
            let dropped = unsafe { sender.draggingPasteboard().stringForType(NSPasteboardTypeFileURL) };
            let path = dropped.and_then(|url| NSURL::URLWithString(&url)).and_then(|url| url.path());
            match path {
                Some(path) => {
                    send(Event::Open(path.to_string()));
                    true
                }
                None => false,
            }
        }
    }
);

impl PictureView {
    /// where an event's pointer is in the picture area, in physical pixels from its top left.
    fn place(&self, event: &NSEvent) -> (f32, f32) {
        let at = self.convertPoint_fromView(event.locationInWindow(), None);
        let scale = f32::from_bits(SCALE.load(Ordering::Relaxed)) as f64;
        ((at.x * scale) as f32, (at.y * scale) as f32)
    }

    fn button(&self, event: &NSEvent, button: Button, down: bool) {
        let (x, y) = self.place(event);
        send(Event::PointerButton { button, down, x, y, mods: mods(event) });
    }

    fn moved(&self, event: &NSEvent) {
        let (x, y) = self.place(event);
        send(Event::PointerMove { x, y });
    }

    /// takes the picture area's size and scale as they are now, and says so when the size changed.
    fn measured(&self) {
        let scale = self.window().map_or(1.0, |window| window.backingScaleFactor());
        let size = self.bounds().size;
        let (w, h) = (((size.width * scale).round() as u32).max(1), ((size.height * scale).round() as u32).max(1));
        SCALE.store((scale as f32).to_bits(), Ordering::Relaxed);
        // a layer the view is given, not one it makes, is not told the display's scale
        if let Some(layer) = self.layer() {
            layer.setContentsScale(scale);
        }
        if (CLIENT.0.swap(w, Ordering::Relaxed), CLIENT.1.swap(h, Ordering::Relaxed)) != (w, h) {
            send(Event::Resize { w, h });
        }
    }
}

/// a key pressed: the key, and what it types for the few fields that take text.
fn typed(event: &NSEvent) {
    let held = mods(event);
    let key = key(event);
    // command + Q, as everywhere on a mac
    if key == Some(Key::Q) && event.modifierFlags().contains(NSEventModifierFlags::Command) {
        return close(Handle(std::ptr::null()));
    }
    if let Some(key) = key {
        send(Event::Key { key, mods: held });
    }
    // not with command or control held, and not the private characters appkit gives the arrows and their like
    if !held.ctrl {
        for c in event.characters().map(|typed| typed.to_string()).unwrap_or_default().chars() {
            if !c.is_control() && !('\u{f700}'..='\u{f8ff}').contains(&c) {
                send(Event::Char(c));
            }
        }
    }
}

/// the menu bar: the program's own menu, then the right-click menu's sections and rows (`keys::bar`), each with its key.
fn menu_bar(mtm: MainThreadMarker, delegate: &Delegate) -> Retained<NSMenu> {
    let bar = NSMenu::new(mtm);
    let add = |menu: Retained<NSMenu>| {
        let item = NSMenuItem::new(mtm);
        item.setSubmenu(Some(&menu));
        bar.addItem(&item);
    };
    let item = |title: &str, action: objc2::runtime::Sel, (equivalent, mask): (String, NSEventModifierFlags)| {
        let item = unsafe { NSMenuItem::initWithTitle_action_keyEquivalent(mtm.alloc(), &NSString::from_str(title), Some(action), &NSString::from_str(&equivalent)) };
        item.setKeyEquivalentModifierMask(mask);
        item
    };
    let target: &AnyObject = delegate.as_ref();
    let (mut rows, mut sliders) = (Vec::new(), Vec::new());
    // the program's: appkit titles it with the program's name. about and settings first, as a mac's programs have
    // them (the owner's ask, 2026-12-06)
    let own = NSMenu::new(mtm);
    let command = NSEventModifierFlags::Command;
    for (name, does, shown) in [("about eyepiece", Chosen::Unkeyed(keys::Unkeyed::About), (String::new(), NSEventModifierFlags::empty())), ("settings…", Chosen::Key(keys::SETTINGS.0, keys::SETTINGS.1), equivalent(keys::SETTINGS.0, keys::SETTINGS.1))] {
        let row = item(name, sel!(menuPicked:), shown);
        unsafe { row.setTarget(Some(target)) };
        row.setTag(rows.len() as isize);
        rows.push(does);
        own.addItem(&row);
        own.addItem(&NSMenuItem::separatorItem(mtm));
    }
    own.addItem(&item("hide eyepiece", sel!(hide:), ("h".into(), command)));
    own.addItem(&item("hide others", sel!(hideOtherApplications:), ("h".into(), command | NSEventModifierFlags::Option)));
    own.addItem(&item("show all", sel!(unhideAllApplications:), (String::new(), NSEventModifierFlags::empty())));
    own.addItem(&NSMenuItem::separatorItem(mtm));
    own.addItem(&item("quit eyepiece", sel!(terminate:), ("q".into(), command)));
    add(own);
    for (section, chosen) in keys::bar() {
        let menu = NSMenu::initWithTitle(mtm.alloc(), &NSString::from_str(section));
        for row in chosen {
            match row {
                BarRow::Row(name, does) => {
                    let shown = match does {
                        Chosen::Key(key, held) => equivalent(key, held),
                        Chosen::Unkeyed(_) | Chosen::Recent(_) => (String::new(), NSEventModifierFlags::empty()),
                    };
                    let row = item(name, sel!(menuPicked:), shown);
                    unsafe { row.setTarget(Some(target)) };
                    row.setTag(rows.len() as isize);
                    rows.push(does);
                    menu.addItem(&row);
                }
                BarRow::Recent => {
                    // filled in each time it opens (`menuWillOpen:`)
                    let recent = NSMenu::initWithTitle(mtm.alloc(), &NSString::from_str("open recent"));
                    recent.setDelegate(Some(ProtocolObject::from_ref(delegate)));
                    let row = NSMenuItem::new(mtm);
                    row.setTitle(&NSString::from_str("open recent"));
                    row.setSubmenu(Some(&recent));
                    menu.addItem(&row);
                    RECENT_MENU.set(Some(recent));
                }
                BarRow::Slider(slider) => {
                    // set where the speed, volume or zoom is each time its menu opens (`menuWillOpen:`)
                    menu.setDelegate(Some(ProtocolObject::from_ref(delegate)));
                    let (view, bar, said) = slider_row(mtm, slider, target, sliders.len());
                    let row = NSMenuItem::new(mtm);
                    row.setView(Some(&view));
                    menu.addItem(&row);
                    sliders.push((slider, bar, said));
                }
            }
        }
        add(menu);
    }
    ROWS.set(rows);
    SLIDERS.set(sliders);
    bar
}

/// a slider's row of the menu bar: its name, the slider and what it is at, as wide as a menu's row
fn slider_row(mtm: MainThreadMarker, slider: Slider, target: &AnyObject, tag: usize) -> (Retained<NSView>, Retained<NSSlider>, Retained<NSTextField>) {
    let view = NSView::initWithFrame(mtm.alloc(), NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(260.0, 26.0)));
    let name = NSTextField::labelWithString(&NSString::from_str(slider.name()), mtm);
    name.setFrame(NSRect::new(NSPoint::new(20.0, 4.0), NSSize::new(56.0, 18.0)));
    let (low, high, stops) = slider.ends();
    let bar = unsafe { NSSlider::sliderWithValue_minValue_maxValue_target_action(low, low, high, Some(target), Some(sel!(sliderMoved:)), mtm) };
    bar.setFrame(NSRect::new(NSPoint::new(76.0, 3.0), NSSize::new(124.0, 20.0)));
    bar.setTag(tag as isize);
    bar.setContinuous(true);
    if stops > 0 {
        bar.setNumberOfTickMarks(stops as isize);
        bar.setAllowsTickMarkValuesOnly(true);
    }
    let said = NSTextField::labelWithString(&NSString::from_str(""), mtm);
    said.setFrame(NSRect::new(NSPoint::new(204.0, 4.0), NSSize::new(52.0, 18.0)));
    for part in [&*name as &NSView, &bar, &said] {
        view.addSubview(part);
    }
    (view, bar, said)
}

/// the files last opened, the newest first, for open recent. any thread.
static RECENT: Mutex<Vec<std::path::PathBuf>> = Mutex::new(Vec::new());

/// the files last opened, which open recent lists when it opens. any thread.
pub fn recent(files: &[std::path::PathBuf]) {
    let mut kept = RECENT.lock().unwrap();
    if *kept != files {
        *kept = files.to_vec();
    }
}

/// open recent's rows: each file by its name, the newest first, or a row that says there is none.
fn list_recent(mtm: MainThreadMarker, menu: &NSMenu, target: &AnyObject) {
    menu.removeAllItems();
    let files = RECENT.lock().unwrap().clone();
    if files.is_empty() {
        let none = unsafe { NSMenuItem::initWithTitle_action_keyEquivalent(mtm.alloc(), &NSString::from_str("no recent files"), None, &NSString::from_str("")) };
        menu.addItem(&none);
    }
    for (i, file) in files.iter().enumerate() {
        let name = file.file_name().map_or_else(|| file.to_string_lossy(), |name| name.to_string_lossy());
        let row = unsafe { NSMenuItem::initWithTitle_action_keyEquivalent(mtm.alloc(), &NSString::from_str(&name), Some(sel!(recentPicked:)), &NSString::from_str("")) };
        unsafe { row.setTarget(Some(target)) };
        row.setTag(i as isize);
        row.setToolTip(Some(&NSString::from_str(&file.to_string_lossy())));
        menu.addItem(&row);
    }
    RECENT_LISTED.set(files);
}

/// what the speed, the volume and the zoom are now, as f32 bits, for the menu bar's sliders
static LEVELS: [AtomicU32; 3] = [AtomicU32::new(0), AtomicU32::new(0), AtomicU32::new(0)];

/// the speed, the volume and the zoom the menu bar's sliders show when a menu opens. any thread.
pub fn levels(speed: f64, volume: f32, zoom: f32) {
    for (level, value) in LEVELS.iter().zip([speed as f32, volume, zoom]) {
        level.store(value.to_bits(), Ordering::Relaxed);
    }
}

/// a slider's level now
fn level(slider: Slider) -> f64 {
    let at = match slider {
        Slider::Speed => 0,
        Slider::Volume => 1,
        Slider::Zoom => 2,
    };
    f64::from(f32::from_bits(LEVELS[at].load(Ordering::Relaxed)))
}

/// a key as the menu bar shows it: appkit's character for it, and what is held. none for a key it has no character for.
fn equivalent(key: Key, held: Mods) -> (String, NSEventModifierFlags) {
    let c = match key {
        Key::Space => ' ',
        Key::Enter => '\r',
        Key::Escape => '\u{1b}',
        Key::Backspace => '\u{8}',
        Key::Delete => '\u{f728}',
        Key::Tab => '\t',
        Key::Left => '\u{f702}',
        Key::Right => '\u{f703}',
        Key::Up => '\u{f700}',
        Key::Down => '\u{f701}',
        Key::Home => '\u{f729}',
        Key::End => '\u{f72b}',
        Key::PageUp => '\u{f72c}',
        Key::PageDown => '\u{f72d}',
        Key::F5 => '\u{f708}',
        Key::Digit0 => '0',
        Key::Digit1 => '1',
        Key::Digit2 => '2',
        Key::Minus => '-',
        Key::Equals => '=',
        Key::BracketLeft => '[',
        Key::BracketRight => ']',
        Key::Comma => ',',
        Key::Slash => '/',
        Key::BrowserBack | Key::BrowserForward | Key::Other => return (String::new(), NSEventModifierFlags::empty()),
        letter => format!("{letter:?}").to_ascii_lowercase().chars().next().unwrap_or(' '),
    };
    let mut mask = NSEventModifierFlags::empty();
    for (on, flag) in [(held.shift, NSEventModifierFlags::Shift), (held.alt, NSEventModifierFlags::Option), (held.ctrl, NSEventModifierFlags::Command)] {
        if on {
            mask |= flag;
        }
    }
    (c.to_string(), mask)
}

/// which of shift, option and control or command are held: command does here what control does on windows.
fn mods(event: &NSEvent) -> Mods {
    let held = event.modifierFlags();
    Mods { shift: held.contains(NSEventModifierFlags::Shift), alt: held.contains(NSEventModifierFlags::Option), ctrl: held.contains(NSEventModifierFlags::Command) || held.contains(NSEventModifierFlags::Control) }
}

/// a key by its place on the keyboard, as an american layout letters it: for a layout that types no latin letters.
fn by_place(code: u16) -> Key {
    match code {
        0 => Key::A,
        8 => Key::C,
        2 => Key::D,
        14 => Key::E,
        3 => Key::F,
        5 => Key::G,
        4 => Key::H,
        34 => Key::I,
        38 => Key::J,
        40 => Key::K,
        37 => Key::L,
        46 => Key::M,
        45 => Key::N,
        31 => Key::O,
        35 => Key::P,
        12 => Key::Q,
        15 => Key::R,
        1 => Key::S,
        17 => Key::T,
        9 => Key::V,
        13 => Key::W,
        16 => Key::Y,
        6 => Key::Z,
        29 => Key::Digit0,
        18 => Key::Digit1,
        19 => Key::Digit2,
        27 => Key::Minus,
        24 => Key::Equals,
        33 => Key::BracketLeft,
        30 => Key::BracketRight,
        43 => Key::Comma,
        44 => Key::Slash,
        _ => Key::Other,
    }
}

/// a key press as one of our keys: the keys with no letter by their place on the keyboard, the rest by the letter the
/// layout gives them, whatever is held with them.
fn key(event: &NSEvent) -> Option<Key> {
    let code = event.keyCode();
    Some(match code {
        49 => Key::Space,
        36 | 76 => Key::Enter,
        53 => Key::Escape,
        51 => Key::Backspace,
        117 => Key::Delete,
        48 => Key::Tab,
        123 => Key::Left,
        124 => Key::Right,
        126 => Key::Up,
        125 => Key::Down,
        115 => Key::Home,
        119 => Key::End,
        116 => Key::PageUp,
        121 => Key::PageDown,
        96 => Key::F5,
        _ => match event.charactersIgnoringModifiers().and_then(|typed| typed.to_string().chars().next()).map(|c| c.to_ascii_lowercase()) {
            Some('0' | ')') => Key::Digit0,
            Some('1' | '!') => Key::Digit1,
            Some('2' | '@') => Key::Digit2,
            Some('-' | '_') => Key::Minus,
            Some('=' | '+') => Key::Equals,
            Some('[' | '{') => Key::BracketLeft,
            Some(']' | '}') => Key::BracketRight,
            Some(',' | '<') => Key::Comma,
            Some('/' | '?') => Key::Slash,
            Some('a') => Key::A,
            Some('c') => Key::C,
            Some('d') => Key::D,
            Some('e') => Key::E,
            Some('f') => Key::F,
            Some('g') => Key::G,
            Some('h') => Key::H,
            Some('i') => Key::I,
            Some('j') => Key::J,
            Some('k') => Key::K,
            Some('l') => Key::L,
            Some('m') => Key::M,
            Some('n') => Key::N,
            Some('o') => Key::O,
            Some('p') => Key::P,
            Some('q') => Key::Q,
            Some('r') => Key::R,
            Some('s') => Key::S,
            Some('t') => Key::T,
            Some('v') => Key::V,
            Some('w') => Key::W,
            Some('y') => Key::Y,
            Some('z') => Key::Z,
            Some(c) if !c.is_ascii() => by_place(code),
            Some(_) => Key::Other,
            None => return None,
        },
    })
}

/// the size of the picture area for a clip, in physical pixels: its own size if that fits in 90% of the main
/// display's free area, otherwise fitted to that, and never under 640 x 360 of the design's pixels.
pub fn client_for(video: (usize, usize)) -> (u32, u32) {
    let (max_w, max_h) = (ROOM.0.load(Ordering::Relaxed) as f64, ROOM.1.load(Ordering::Relaxed) as f64);
    let (vw, vh) = (video.0.max(1) as f64, video.1.max(1) as f64);
    let fitted = (max_w / vw).min(max_h / vh).min(1.0);
    (((vw * fitted).round()).max(MIN_CLIENT.0 * points()) as u32, ((vh * fitted).round()).max(MIN_CLIENT.1 * points()) as u32)
}

/// physical pixels for one point on the main display; 1 while no display has said.
fn points() -> f64 {
    Some(f32::from_bits(SCALE.load(Ordering::Relaxed)) as f64).filter(|scale| *scale > 0.0).unwrap_or(1.0)
}

/// the picture area of a window opened with no clip: 1180 x 720 of the design's pixels, as on windows.
pub fn client_for_none() -> (u32, u32) {
    client_for(((1180.0 * points()) as usize, (720.0 * points()) as usize))
}

/// where a window with `client` physical pixels of picture goes: centered in the display's free area.
fn placed(screen: &NSScreen, client: (u32, u32)) -> NSRect {
    let (scale, room) = (screen.backingScaleFactor(), screen.visibleFrame());
    let size = NSSize::new(client.0 as f64 / scale, client.1 as f64 / scale);
    NSRect::new(NSPoint::new(room.origin.x + (room.size.width - size.width) / 2.0, room.origin.y + (room.size.height - size.height) / 2.0), size)
}

/// takes the main display's scale and free area, which `client_for` reads. call on the main thread, before it.
pub fn measure_display(mtm: MainThreadMarker) {
    let Some(screen) = NSScreen::mainScreen(mtm) else { return };
    let (scale, room) = (screen.backingScaleFactor(), screen.visibleFrame());
    SCALE.store((scale as f32).to_bits(), Ordering::Relaxed);
    ROOM.0.store((room.size.width * scale * 0.9) as u32, Ordering::Relaxed);
    ROOM.1.store((room.size.height * scale * 0.9) as u32, Ordering::Relaxed);
}

/// the window, black, on screen at once. `client` is the picture area in physical pixels. call on the main thread.
pub fn create(client: (u32, u32), events: Sender<Event>) -> Result<Handle, String> {
    let mtm = MainThreadMarker::new().ok_or("the window is made on the main thread")?;
    *EVENTS.lock().unwrap() = Some(events);
    STILL.store(NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion(), Ordering::Relaxed);
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Regular);
    // lives as long as the program: the application and the window hold it without keeping it
    let delegate: Retained<Delegate> = unsafe { msg_send![Delegate::alloc(mtm), init] };
    app.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    app.setMainMenu(Some(&menu_bar(mtm, &delegate)));
    // the dock's picture of the program: a bare program, with no bundle round it, has none of its own
    if let Some(icon) = NSImage::initWithData(objc2::AllocAnyThread::alloc(), &NSData::with_bytes(include_bytes!("../../assets/icon/eyepiece.png"))) {
        unsafe { app.setApplicationIconImage(Some(&icon)) };
    }
    app.finishLaunching();
    let screen = NSScreen::mainScreen(mtm).ok_or("no display")?;
    let rect = placed(&screen, client);
    let style = NSWindowStyleMask::Borderless | NSWindowStyleMask::Resizable | NSWindowStyleMask::Miniaturizable;
    let window: Retained<Frame> = unsafe { msg_send![Frame::alloc(mtm), initWithContentRect: rect, styleMask: style, backing: NSBackingStoreType::Buffered, defer: false] };
    let window: Retained<NSWindow> = Retained::into_super(window);
    unsafe { window.setReleasedWhenClosed(false) };
    window.setTitle(&NSString::from_str("eyepiece"));
    window.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    std::mem::forget(delegate);
    // round as the system's own windows are: the window clear, and its picture area's layer rounded (`round`), so the
    // corners and the shadow follow the rounding. the first frame comes at once
    CORNER.store((system_corner(mtm) as f32).to_bits(), Ordering::Relaxed);
    window.setOpaque(false);
    window.setBackgroundColor(Some(&NSColor::clearColor()));
    window.setHasShadow(true);
    window.setContentMinSize(NSSize::new(MIN_CLIENT.0, MIN_CLIENT.1));
    window.setAcceptsMouseMovedEvents(true);
    let view = PictureView::alloc(mtm).set_ivars(ViewState { wheel: Cell::new(0.0), pressed: RefCell::new(None), restore: Cell::new(None), pointer: Cell::new(Pointer::Arrow), buttons: RefCell::new(None) });
    let view: Retained<PictureView> = unsafe { msg_send![super(view), initWithFrame: NSRect::new(NSPoint::new(0.0, 0.0), rect.size)] };
    // the layer is set up here, before the view has it: the render thread only draws into it
    let layer = CAMetalLayer::new();
    layer.setDevice(MTLCreateSystemDefaultDevice().as_deref());
    layer.setPixelFormat(super::metal::TARGETS[0]);
    // a frame may wait for the display behind one other, not two: a step shows a refresh sooner
    layer.setMaximumDrawableCount(2);
    // the picture's alpha is the file's, not a way to see through the window
    layer.setOpaque(true);
    layer.setContentsScale(screen.backingScaleFactor());
    layer.setDrawableSize(CGSize { width: client.0 as f64, height: client.1 as f64 });
    view.setLayer(Some(&layer));
    view.setWantsLayer(true);
    // the pointer's moves and its leaving, wherever the view's edges are
    let tracking = NSTrackingAreaOptions::MouseMoved | NSTrackingAreaOptions::MouseEnteredAndExited | NSTrackingAreaOptions::ActiveAlways | NSTrackingAreaOptions::InVisibleRect;
    let area = unsafe { NSTrackingArea::initWithRect_options_owner_userInfo(mtm.alloc(), view.bounds(), tracking, Some(&view), None) };
    view.addTrackingArea(&area);
    view.registerForDraggedTypes(&NSArray::from_slice(&[unsafe { NSPasteboardTypeFileURL }]));
    window.setContentView(Some(&view));
    round(&view, true);
    window.makeFirstResponder(Some(&view));
    let buttons = Buttons::new(mtm);
    buttons.place(&window);
    view.ivars().buttons.replace(Some(buttons));
    view.measured();
    window.makeKeyAndOrderFront(None);
    #[allow(deprecated)]
    app.activateIgnoringOtherApps(true);
    watch(&window);
    // the layer lives as long as the view, which is kept
    let handle = Handle(Retained::as_ptr(&layer));
    WINDOW.set(Some((window, view)));
    Ok(handle)
}

/// runs the window's events until it closes. call on the thread that made the window.
pub fn run() {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let app = NSApplication::sharedApplication(mtm);
    while !CLOSED.load(Ordering::Relaxed) {
        // what appkit hands out while one event is dealt with is let go when it is done
        objc2::rc::autoreleasepool(|_| {
            if let Some(event) = app.nextEventMatchingMask_untilDate_inMode_dequeue(NSEventMask::Any, Some(&NSDate::distantFuture()), unsafe { NSDefaultRunLoopMode }, true) {
                app.sendEvent(&event);
            }
        });
    }
}

/// grows the window so its picture area is at least `client`, centered: for a newly opened clip. the window never
/// shrinks, and a fullscreen or zoomed one stays as it is.
pub fn fit(_window: Handle, client: (u32, u32)) {
    on_main(move |window, view, _| {
        let now = (CLIENT.0.load(Ordering::Relaxed), CLIENT.1.load(Ordering::Relaxed));
        let client = (client.0.max(now.0), client.1.max(now.1));
        let Some(screen) = window.screen() else { return };
        if client != now && view.ivars().restore.get().is_none() && !window.isZoomed() {
            window.setFrame_display(placed(&screen, client), true);
        }
    });
}

/// physical pixels for one of the design's pixels on the display the window is on: 2 on a retina display.
pub fn scale(_window: Handle) -> f32 {
    f32::from_bits(SCALE.load(Ordering::Relaxed)).max(0.5)
}

pub fn client_size(_window: Handle) -> (u32, u32) {
    (CLIENT.0.load(Ordering::Relaxed), CLIENT.1.load(Ordering::Relaxed))
}

/// asks the window to show a title, without waiting for it. mission control and the window menu show the title.
pub fn set_title(_window: Handle, title: &str) {
    let title = title.to_string();
    on_main(move |window, _, _| window.setTitle(&NSString::from_str(&title)));
}

/// has the window follow the pointer, whose button is down, until the button comes up. the picture keeps playing
/// meanwhile.
pub fn begin_move(_window: Handle) {
    on_main(|window, view, _| {
        // only while the button is still down: a quick flick may have ended before this arrives
        let (Some(pressed), true) = (view.ivars().pressed.take(), NSEvent::pressedMouseButtons() & 1 != 0) else { return };
        window.performWindowDragWithEvent(&pressed);
        // the system has the drag from here, and the button's release with it: the controls are told it is up
        view.button(&pressed, Button::Left, false);
    });
}

pub fn minimize(_window: Handle) {
    on_main(|window, _, _| window.miniaturize(None));
}

/// fills the display's free area with the window, or puts it back.
pub fn toggle_maximize(_window: Handle) {
    on_main(|window, _, _| window.zoom(None));
}

pub fn close(_window: Handle) {
    // exports running hold a close: the player asks first, in a window brought back from the dock so the ask is seen
    if HOLD.load(Ordering::Relaxed) {
        on_main(|window, _, _| {
            if window.isMiniaturized() {
                window.deminiaturize(None);
            }
        });
        return send(Event::CloseAsked);
    }
    on_main(|window, _, mtm| {
        send(Event::Close);
        window.close();
        CLOSED.store(true, Ordering::Relaxed);
        // the event loop is waiting for an event: this one tells it to look again
        let wake = NSEvent::otherEventWithType_location_modifierFlags_timestamp_windowNumber_context_subtype_data1_data2(NSEventType::ApplicationDefined, NSPoint::new(0.0, 0.0), NSEventModifierFlags::empty(), 0.0, 0, None, 0, 0, 0);
        if let Some(wake) = wake {
            NSApplication::sharedApplication(mtm).postEvent_atStart(&wake, true);
        }
    });
}

/// fills a display with the picture area, or puts the window back as it was. `next_display` fills the display
/// after the one the window is on, whether or not it is fullscreen already. the menu bar and the dock step aside.
pub fn set_fullscreen(_window: Handle, on: bool, next_display: bool) {
    on_main(move |window, view, mtm| {
        let (app, restore) = (NSApplication::sharedApplication(mtm), &view.ivars().restore);
        if !on {
            if let Some(was) = restore.take() {
                app.setPresentationOptions(NSApplicationPresentationOptions::Default);
                window.setStyleMask(NSWindowStyleMask::Borderless | NSWindowStyleMask::Resizable | NSWindowStyleMask::Miniaturizable);
                window.setHasShadow(true);
                window.setFrame_display(was, true);
                round(view, true);
                if let Some(buttons) = view.ivars().buttons.borrow().as_ref() {
                    buttons.place(window);
                }
                window.makeFirstResponder(Some(view));
            }
            return;
        }
        let screens = NSScreen::screens(mtm);
        let Some(mut screen) = window.screen() else { return };
        if next_display {
            let at = screens.iter().position(|s| s == screen).unwrap_or(0);
            if let Some(next) = screens.iter().nth((at + 1) % screens.len().max(1)) {
                screen = next;
            }
        }
        if restore.get().is_none() {
            restore.set(Some(window.frame()));
        }
        app.setPresentationOptions(NSApplicationPresentationOptions::HideDock | NSApplicationPresentationOptions::HideMenuBar);
        // no edges that resize and no shadow while it fills the display
        window.setStyleMask(NSWindowStyleMask::Borderless | NSWindowStyleMask::Miniaturizable);
        window.setHasShadow(false);
        round(view, false);
        window.setFrame_display(screen.frame(), true);
        if let Some(buttons) = view.ivars().buttons.borrow().as_ref() {
            buttons.place(window);
        }
        window.makeFirstResponder(Some(view));
    });
}

/// the pointer over the picture area: none (fullscreen with the controls away), the arrow, or one that says what a
/// press would do. in markup mode: the cross draws, the i-beam types, a hand moves marks and a diagonal scales one.
#[derive(Clone, Copy, PartialEq)]
pub enum Pointer {
    Hidden,
    Arrow,
    Cross,
    /// two ways, left and right: on an edge that resizes a part of the browser
    Resize,
    /// a hand: on a panel's header, which drags the panel, or on a mark, which a drag moves
    Move,
    Text,
    /// on a handle of a mark: the arrow here. appkit's only public diagonal pointer (`frameResizeCursorFromPosition`)
    /// is newer than the macos 13 the player runs on
    ScaleNwse,
    ScaleNesw,
}

/// room at the strip's left for the system's window buttons, in the design's pixels.
pub fn buttons_room() -> Option<f32> {
    Some(BUTTONS_ROOM)
}

/// shows the system's window buttons, or hides them: they come and go with the strip.
pub fn show_buttons(_window: Handle, shown: bool) {
    on_main(move |_, view, _| {
        if let Some(buttons) = view.ivars().buttons.borrow().as_ref() {
            buttons.setHidden(!shown);
        }
    });
}

/// which pointer shows while it is over the picture area.
pub fn show_pointer(_window: Handle, pointer: Pointer) {
    on_main(move |window, view, _| {
        view.ivars().pointer.set(pointer);
        // hidden until it next moves, which brings the controls back and the pointer with them: hiding it outright
        // would hide it on every display, with no move over this window to bring it back
        if pointer == Pointer::Hidden {
            NSCursor::setHiddenUntilMouseMoves(true);
        }
        window.invalidateCursorRectsForView(view);
    });
}

/// puts text on the clipboard.
pub fn copy_text(text: &str) -> bool {
    let board = NSPasteboard::generalPasteboard();
    board.clearContents();
    board.setString_forType(&NSString::from_str(text), unsafe { NSPasteboardTypeString })
}

/// the text on the clipboard, when it holds any: for a field being typed into.
pub fn pasted_text() -> Option<String> {
    NSPasteboard::generalPasteboard().stringForType(unsafe { NSPasteboardTypeString }).map(|text| text.to_string())
}

/// puts a picture on the clipboard, as a png of 8 bits a channel. `pixels` is red, green, blue, alpha, 16 bits each,
/// row by row from the top.
pub fn copy_picture(width: u32, height: u32, pixels: &[u16]) -> bool {
    let narrow: Vec<u8> = pixels.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]].map(|v| ((v as u32 * 255 + 32767) / 65535) as u8)).collect();
    let mut file = Vec::new();
    let mut encoder = png::Encoder::new(&mut file, width, height);
    encoder.set_color(png::ColorType::Rgb);
    if encoder.write_header().and_then(|mut writer| writer.write_image_data(&narrow)).is_err() {
        return false;
    }
    let board = NSPasteboard::generalPasteboard();
    board.clearContents();
    board.setData_forType(Some(&NSData::with_bytes(&file)), unsafe { NSPasteboardTypePNG })
}

/// a later launch handed over its file, or with none asked only for the window (instance.rs): the file opens in a
/// tab, and the window comes to the front, out of the dock if it was there.
pub fn handed(path: String) {
    if !path.is_empty() {
        send(Event::Open(path));
    }
    on_main(|window, _, mtm| {
        if window.isMiniaturized() {
            window.deminiaturize(None);
        }
        window.makeKeyAndOrderFront(None);
        #[allow(deprecated)]
        NSApplication::sharedApplication(mtm).activateIgnoringOtherApps(true);
    });
}

/// the paths of the files among urls the system hands over
fn paths(urls: &NSArray<NSURL>) -> Vec<String> {
    urls.iter().filter(|url| url.isFileURL()).filter_map(|url| url.path()).map(|path| path.to_string()).collect()
}

/// shows a file in finder, selected in its folder's window; a line in the window says so when finder could not.
pub fn reveal(file: &std::path::Path, wake: Sender<Event>) {
    let file = file.to_string_lossy().into_owned();
    on_main(move |_, _, _| {
        if !NSWorkspace::sharedWorkspace().selectFile_inFileViewerRootedAtPath(Some(&NSString::from_str(&file)), &NSString::new()) {
            let _ = wake.send(Event::Toast("finder could not show the file".into()));
        }
    });
}

/// opens a page in the system's browser, or a file in the program the system gives it; a line in the window says so
/// when it could not. the player itself sends nothing.
pub fn open_url(url: &str, wake: Sender<Event>) {
    let url = url.to_string();
    on_main(move |_, _, _| {
        // a path is a file's url, anything else is taken as a url as written
        let link = if url.starts_with('/') { Some(NSURL::fileURLWithPath(&NSString::from_str(&url))) } else { NSURL::URLWithString(&NSString::from_str(&url)) };
        if !link.is_some_and(|link| NSWorkspace::sharedWorkspace().openURL(&link)) {
            let _ = wake.send(Event::Toast("the system could not open the link".into()));
        }
    });
}

/// the system's folder picker, for where exports are saved, as windows has it (`Event::Folder`): not built on the mac
/// yet, which says so. exports go beside the clip meanwhile.
pub fn choose_folder(_window: Handle, _from: Option<std::path::PathBuf>, wake: Sender<Event>) {
    let _ = wake.send(Event::Toast("choosing a folder is not built on the mac yet: exports go beside the clip".into()));
}

/// whether the system asks for less motion: the controls then stand still.
pub fn reduce_motion() -> bool {
    STILL.load(Ordering::Relaxed)
}

/// the time of day on the user's clock, as hours and minutes: 14:32.
pub fn clock() -> String {
    let now = NSCalendar::currentCalendar().components_fromDate(NSCalendarUnit::Hour | NSCalendarUnit::Minute, &NSDate::now());
    format!("{:02}:{:02}", now.hour(), now.minute())
}

/// the refresh rate of the display the window is on, in Hz; before that is known the main display's, as the system
/// reports it. 60 if it will not say.
pub fn refresh_rate() -> f64 {
    let known = f32::from_bits(HZ.load(Ordering::Relaxed));
    if known > 0.0 {
        return known as f64;
    }
    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGMainDisplayID() -> u32;
        fn CGDisplayCopyDisplayMode(display: u32) -> *mut c_void;
        fn CGDisplayModeGetRefreshRate(mode: *mut c_void) -> f64;
        fn CGDisplayModeRelease(mode: *mut c_void);
    }
    unsafe {
        let mode = CGDisplayCopyDisplayMode(CGMainDisplayID());
        if mode.is_null() {
            return 60.0;
        }
        let rate = CGDisplayModeGetRefreshRate(mode);
        CGDisplayModeRelease(mode);
        if rate > 0.0 { rate } else { 60.0 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// finder hands files over as urls: each opens by its own path, its escapes undone, and what is not a file is left
    #[test]
    fn finders_urls_open_by_their_paths() {
        let url = |text: &str| NSURL::URLWithString(&NSString::from_str(text)).unwrap();
        let urls = NSArray::from_retained_slice(&[url("file:///clips/a%20b%20%C3%A9.mov"), url("https://tridant.io/"), url("file:///clips/folder/")]);
        assert_eq!(paths(&urls), ["/clips/a b é.mov", "/clips/folder"]);
    }
}
