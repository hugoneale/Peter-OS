//! Passes the mouse and keyboard on to a page. The page is never a window of its
//! own, so it can't be misplaced, covered or left without the keyboard, whatever
//! desktop or graphics card the computer has.

use companion_core::browse::{Cursor, Key, Mouse};
use gtk::{gdk, glib, glib::translate::*, prelude::*};
use webkit2gtk::WebView;

/// Which mouse button is down, so that dragging works.
#[derive(Default, Clone, Copy)]
pub struct Held(bool);

fn now() -> u32 {
    (glib::monotonic_time() / 1000) as u32
}

fn modifiers(key: &Key) -> gdk::ModifierType {
    let mut held = gdk::ModifierType::empty();
    held.set(gdk::ModifierType::CONTROL_MASK, key.ctrl);
    held.set(gdk::ModifierType::SHIFT_MASK, key.shift);
    held.set(gdk::ModifierType::MOD1_MASK, key.alt);
    held
}

/// Fills in an event with `fill` and gives it to the page.
fn send<T>(view: &WebView, kind: gdk::EventType, keyboard: bool, fill: impl FnOnce(&mut T)) {
    let (Some(window), Some(seat)) = (view.window(), view.display().default_seat()) else { return };
    let Some(device) = (if keyboard { seat.keyboard() } else { seat.pointer() }) else { return };
    // SAFETY: every kind of event starts with its type, window and send_event,
    // `T` is the one that belongs to `kind`, and the event owns its window.
    unsafe {
        let event = gdk::ffi::gdk_event_new(kind.into_glib());
        (*event.cast::<gdk::ffi::GdkEventAny>()).window = window.to_glib_full();
        fill(&mut *event.cast::<T>());
        gdk::ffi::gdk_event_set_device(event, device.to_glib_none().0);
        gdk::ffi::gdk_event_set_source_device(event, device.to_glib_none().0);
        let owned: gdk::Event = from_glib_full(event);
        view.event(&owned);
    }
}

pub fn mouse(view: &WebView, held: &mut Held, x: f64, y: f64, what: Mouse) {
    let state = if held.0 { gdk::ModifierType::BUTTON1_MASK } else { gdk::ModifierType::empty() }.into_glib();
    match what {
        Mouse::Move => send::<gdk::ffi::GdkEventMotion>(view, gdk::EventType::MotionNotify, false, |event| {
            (event.x, event.y, event.x_root, event.y_root, event.state, event.time) = (x, y, x, y, state, now());
        }),
        Mouse::Press | Mouse::Release => {
            let down = what == Mouse::Press;
            if down {
                // Pages only answer to a mouse that they have seen arrive.
                mouse(view, held, x, y, Mouse::Move);
            }
            let kind = if down { gdk::EventType::ButtonPress } else { gdk::EventType::ButtonRelease };
            send::<gdk::ffi::GdkEventButton>(view, kind, false, |event| {
                (event.x, event.y, event.x_root, event.y_root, event.state, event.time, event.button) = (x, y, x, y, state, now(), 1);
            });
            held.0 = down;
        }
        Mouse::Leave => send::<gdk::ffi::GdkEventCrossing>(view, gdk::EventType::LeaveNotify, false, |event| {
            (event.x, event.y, event.x_root, event.y_root, event.time) = (-1.0, -1.0, -1.0, -1.0, now());
        }),
        Mouse::Wheel { right, down } => send::<gdk::ffi::GdkEventScroll>(view, gdk::EventType::Scroll, false, |event| {
            (event.x, event.y, event.x_root, event.y_root, event.time) = (x, y, x, y, now());
            event.direction = gdk::ScrollDirection::Smooth.into_glib();
            (event.delta_x, event.delta_y) = (right, down);
        }),
    }
}

fn press(view: &WebView, value: u32, down: bool, state: gdk::ModifierType) {
    // The place of the key on the keyboard, which some pages look at.
    let code = gdk::Keymap::for_display(&view.display()).and_then(|map| map.entries_for_keyval(value).first().map(|key| key.keycode()));
    let kind = if down { gdk::EventType::KeyPress } else { gdk::EventType::KeyRelease };
    send::<gdk::ffi::GdkEventKey>(view, kind, true, |event| {
        event.time = now();
        event.state = state.into_glib();
        event.keyval = value;
        event.hardware_keycode = code.unwrap_or_default() as u16;
    });
}

/// Keys that do something, such as the arrows, and shortcuts.
pub fn key(view: &WebView, key: &Key) {
    let value = *gdk::keys::Key::from_name(&key.name);
    if value != 0 && value != 0xff_ffff {
        press(view, value, key.down, modifiers(key));
    }
}

/// Words that were typed, in any language.
pub fn typed(view: &WebView, text: &str) {
    for letter in text.chars() {
        let value = *gdk::keys::Key::from_unicode(letter);
        let state = if letter.is_uppercase() { gdk::ModifierType::SHIFT_MASK } else { gdk::ModifierType::empty() };
        press(view, value, true, state);
        press(view, value, false, state);
    }
}

/// The keyboard is, or is no longer, being used in the page.
pub fn focus(window: &gtk::OffscreenWindow, view: &WebView, on: bool) {
    let Some(own) = window.window() else { return };
    if on {
        view.grab_focus();
    }
    // SAFETY: as in `send`.
    unsafe {
        let event = gdk::ffi::gdk_event_new(gdk::EventType::FocusChange.into_glib());
        let change = &mut *event.cast::<gdk::ffi::GdkEventFocus>();
        change.window = own.to_glib_full();
        change.in_ = i16::from(on);
        let owned: gdk::Event = from_glib_full(event);
        gtk::prelude::WidgetExt::event(window, &owned);
    }
}

pub fn cursor(view: &WebView) -> Cursor {
    match view.window().and_then(|window| window.cursor()).map(|cursor| cursor.cursor_type()) {
        Some(gdk::CursorType::Hand1 | gdk::CursorType::Hand2) => Cursor::Hand,
        Some(gdk::CursorType::Xterm) => Cursor::Text,
        _ => Cursor::Arrow,
    }
}
