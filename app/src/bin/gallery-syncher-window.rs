//! The window alone, with no command line: on Windows a program for the Start menu that opens no console window
//! (the attribute is ignored elsewhere). `gallery-syncher` stays the one for commands.
#![windows_subsystem = "windows"]

fn main() {
    gallery_syncher::window::run();
}
