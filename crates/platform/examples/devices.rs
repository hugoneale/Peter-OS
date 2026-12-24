//! Lists what is connected. `cargo run -p companion_platform --example devices`
//! With a name it opens that device, shows where, and makes it safe to remove.

use companion_platform::{devices, open_device, remove_device};

fn main() {
    let all = devices();
    for device in &all {
        println!("{device:?}");
    }
    let Some(wanted) = std::env::args().nth(1) else { return };
    for device in all.iter().filter(|device| device.name == wanted) {
        println!("open: {:?}", open_device(device));
        let again = devices().into_iter().find(|other| other.id == device.id);
        println!("now: {again:?}");
        println!("remove: {:?}", remove_device(device));
    }
}
