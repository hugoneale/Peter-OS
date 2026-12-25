//! Robot checks, such as reCAPTCHA, that belong to another website and are put
//! inside a page. Some keep asking unless they can remember their answer in a
//! cookie. The user may allow that on one website at a time.
//!
//! WebKit can only allow the cookies of every other website or of none, so
//! a rule in each page takes them away again from everybody but the checks.

use gtk::{gio, glib, glib::{prelude::*, translate::*}};
use std::{ffi::CStr, path::Path};
use webkit2gtk::{UserContentManager, ffi};

/// The addresses of the well-known checks. WebKit's rules allow no "or".
const CHECKS: [&str; 11] = [
    r"^https://www\.google\.com/recaptcha/",
    r"^https://www\.recaptcha\.net/",
    r"^https://([^/:]+\.)?hcaptcha\.com/",
    r"^https://challenges\.cloudflare\.com/",
    r"^https://([^/:]+\.)?captcha-delivery\.com/",
    r"^https://([^/:]+\.)?arkoselabs\.com/",
    r"^https://([^/:]+\.)?funcaptcha\.com/",
    r"^https://([^/:]+\.)?px-cloud\.net/",
    r"^https://([^/:]+\.)?perimeterx\.net/",
    r"^https://([^/:]+\.)?px-captcha\.com/",
    r"^https://([^/:]+\.)?geetest\.com/",
];

fn rules() -> String {
    let mut rules = vec![serde_json::json!({ "trigger": { "url-filter": ".*", "load-type": ["third-party"] }, "action": { "type": "block-cookies" } })];
    rules.extend(CHECKS.map(|check| serde_json::json!({ "trigger": { "url-filter": check }, "action": { "type": "ignore-previous-rules" } })));
    serde_json::Value::Array(rules).to_string()
}

/// The rule, once WebKit has made it ready.
pub struct Rule(*mut ffi::WebKitUserContentFilter);

impl Rule {
    pub fn add_to(&self, scripts: &UserContentManager) {
        // SAFETY: the rule is kept until this is dropped, and `scripts` keeps its own.
        unsafe { ffi::webkit_user_content_manager_add_filter(scripts.to_glib_none().0, self.0) }
    }
}

impl Drop for Rule {
    fn drop(&mut self) {
        // SAFETY: this was given to us to keep, and is let go of once.
        unsafe { ffi::webkit_user_content_filter_unref(self.0) }
    }
}

/// Calls back with the rule. If it can't be made, nothing is ever allowed.
pub fn make(folder: &Path, ready: impl FnOnce(Rule) + 'static) {
    type Ready = Box<dyn FnOnce(Rule)>;
    unsafe extern "C" fn made(store: *mut glib::gobject_ffi::GObject, result: *mut gio::ffi::GAsyncResult, ready: glib::ffi::gpointer) {
        // SAFETY: WebKit calls this once, with what was given to it below.
        unsafe {
            let ready = Box::from_raw(ready.cast::<Ready>());
            let mut error = std::ptr::null_mut();
            let rule = ffi::webkit_user_content_filter_store_save_finish(store.cast(), result, &mut error);
            if error.is_null() && !rule.is_null() {
                ready(Rule(rule));
            } else if !error.is_null() {
                eprintln!("The rule for robot checks: {}", CStr::from_ptr((*error).message).to_string_lossy());
                glib::ffi::g_error_free(error);
            }
        }
    }
    let ready: Box<Ready> = Box::new(Box::new(ready));
    let rules = glib::Bytes::from_owned(rules().into_bytes());
    // SAFETY: WebKit copies the words it needs, and keeps the store until it is done.
    unsafe {
        let store = ffi::webkit_user_content_filter_store_new(folder.to_glib_none().0);
        ffi::webkit_user_content_filter_store_save(store, "robot-checks".to_glib_none().0, rules.to_glib_none().0, std::ptr::null_mut(), Some(made), Box::into_raw(ready).cast());
        glib::gobject_ffi::g_object_unref(store.cast());
    }
}
