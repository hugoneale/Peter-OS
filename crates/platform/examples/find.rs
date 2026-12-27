//! Says where this computer's files are looked for, how many there are and how
//! long it takes, and whether pictures that are only kept online can be shown
//! without fetching them. It writes no names of files, and changes nothing.

use companion_core::{
    files::{Item, Kind},
    finder::{Finder, tidy},
};
use std::time::Instant;

fn main() {
    let folders = companion_platform::folders();
    let begun = Instant::now();
    let also = folders.also.map(|also| also()).unwrap_or_default();
    println!("other places: {} in {:?}", also.len(), begun.elapsed());
    let mut finder = Finder::default();
    let begun = Instant::now();
    finder.look_everywhere(tidy(folders.all().into_iter().chain(also)), &[], None);
    println!("looked everywhere in {:?}", begun.elapsed());
    for place in finder.places() {
        println!("{:>7} {:?} refused {} full {} {}", place.count, place.state, place.refused, place.full, place.path.display());
    }
    let items = finder.items();
    let online: Vec<&Item> = items.iter().filter(|item| item.online_only).collect();
    println!("{} files, {} of them only online. Other people here: {}", items.len(), online.len(), companion_platform::other_people().len());
    let photos: Vec<&&Item> = online.iter().filter(|item| item.kind == Kind::Photo).collect();
    let (mut shown, mut fetched) = (0, 0);
    let begun = Instant::now();
    let tried: Vec<_> = photos.iter().step_by((photos.len() / 12).max(1)).take(12).collect();
    for item in &tried {
        shown += usize::from(companion_platform::small_picture(&item.path, 480).is_some());
        // Looked at again, to see whether it is still only online.
        let again = companion_core::files::is_only_online(&item.path);
        fetched += usize::from(!again);
    }
    println!("small pictures of {} online ones: {shown} shown, {fetched} fetched whole, in {:?}", tried.len(), begun.elapsed());
}
