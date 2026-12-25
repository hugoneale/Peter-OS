//! Prints what Companion can find out about this computer.
//! `cargo run -p companion_platform --example check-around`
//! With `--change` it also changes the sound and the brightness a little, puts
//! them back, and looks for Wi-Fi networks. Nothing else is ever changed.

use companion_platform::*;

/// Neighbours' network names are not ours to write down.
fn hidden(name: &str) -> String {
    format!("{}...", name.chars().take(2).collect::<String>())
}

fn show(found: Result<Vec<Network>>) {
    match found {
        Ok(found) => {
            println!("networks: {}", found.len());
            for mut network in found {
                network.name = hidden(&network.name);
                println!("  {network:?}");
            }
        }
        Err(why) => println!("networks: {why}"),
    }
}

fn main() {
    let change = std::env::args().any(|word| word == "--change");
    println!("computer: {}", about_computer());
    let mut now = online();
    now.wifi = now.wifi.as_deref().map(hidden);
    println!("online: {now:?}");
    show(networks(change));
    let sound = volume();
    println!("volume: {sound:?}");
    let bright = brightness();
    println!("brightness: {bright:?}");
    println!("battery: {:?}", battery());
    println!("other browser: {:?}, can call: {}", other_browser(), can_call());
    let all = devices();
    println!("devices: {}", all.len());
    for device in all {
        println!("  {:?} “{}” wireless={} known={} connected={} battery={:?} free={:?} trouble={:?}", device.kind, device.name, device.wireless, device.known, device.connected, device.battery, device.place.as_deref().and_then(free_space), device.trouble);
    }
    if !change {
        return;
    }
    if let Some((loud, off)) = sound {
        let other = if loud > 50 { loud - 5 } else { loud + 5 };
        println!("set volume to {other}: {:?}, now {:?}", set_volume(other, off), volume());
        println!("put back: {:?}, now {:?}", set_volume(loud, off), volume());
    }
    if let Some(was) = bright {
        let other = if was > 50 { was - 10 } else { was + 10 };
        println!("set brightness to {other}: {:?}", set_brightness(other));
        std::thread::sleep(std::time::Duration::from_secs(2));
        println!("now {:?}", brightness());
        // Anything under 10 comes back as 10, which is as dark as Companion goes.
        println!("put back: {:?}, now {:?}", set_brightness(was), brightness());
    }
}
