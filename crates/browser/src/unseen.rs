//! The window that pages are drawn in, which is never on the screen.
//!
//! GTK has one of these already, but WebKit tells websites that it is 0 by 0 in
//! size, and the checks for robots look at that. WebKit asks an ordinary window
//! for its real size. So this is an ordinary window to WebKit, and does
//! everything else exactly as GTK's own unseen window does.

use gtk::{cairo, gdk, glib::{self, translate::*}, prelude::*, subclass::prelude::*};

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct Unseen;

    #[glib::object_subclass]
    impl ObjectSubclass for Unseen {
        const NAME: &'static str = "CompanionUnseenWindow";
        type Type = super::Unseen;
        type ParentType = gtk::Window;

        fn class_init(class: &mut Self::Class) {
            // SAFETY: both kinds of window are made from an ordinary one, and add
            // nothing of their own to it, so what works on one works on the other.
            // GTK's class is kept for as long as the program runs.
            unsafe {
                let theirs = glib::gobject_ffi::g_type_class_ref(gtk::ffi::gtk_offscreen_window_get_type());
                let ours = std::ptr::from_mut(class);
                let (from, to) = (&*theirs.cast::<gtk::ffi::GtkWidgetClass>(), &mut *ours.cast::<gtk::ffi::GtkWidgetClass>());
                to.realize = from.realize;
                to.show = from.show;
                to.hide = from.hide;
                to.get_preferred_width = from.get_preferred_width;
                to.get_preferred_height = from.get_preferred_height;
                to.size_allocate = from.size_allocate;
                (*ours.cast::<gtk::ffi::GtkContainerClass>()).check_resize = (*theirs.cast::<gtk::ffi::GtkContainerClass>()).check_resize;
            }
        }
    }

    impl ObjectImpl for Unseen {}
    impl WidgetImpl for Unseen {}
    impl ContainerImpl for Unseen {}
    impl BinImpl for Unseen {}
    impl WindowImpl for Unseen {}
}

glib::wrapper! {
    pub struct Unseen(ObjectSubclass<imp::Unseen>) @extends gtk::Window, gtk::Bin, gtk::Container, gtk::Widget, @implements gtk::Buildable;
}

pub fn window() -> gtk::Window {
    glib::Object::new::<Unseen>().upcast()
}

/// What is drawn in the window now.
pub fn picture(window: &gtk::Window) -> Option<cairo::Surface> {
    let window: gdk::Window = window.window()?;
    // SAFETY: the window is an unseen one, and keeps the picture while it is used.
    unsafe {
        let picture = gdk::ffi::gdk_offscreen_window_get_surface(window.to_glib_none().0);
        (!picture.is_null()).then(|| cairo::Surface::from_raw_none(picture))
    }
}
