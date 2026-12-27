//! The player as a program beside the main one, as it is on Linux.

fn main() {
    companion_core::log::start_part("player");
    companion_player::run(std::env::args_os().skip(1).map(Into::into).collect());
}
