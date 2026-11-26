// Helpers for capture and text matching are used by the macOS backend today; Linux and Windows
// backends will use them too.
#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

mod cli;
mod frame;
mod geometry;
mod keys;
mod locator;
mod mcp;
mod platform;
mod policy;
mod refs;
mod text;
mod tools;
mod ui;
mod util;

fn main() {
    std::process::exit(cli::main(std::env::args().skip(1).collect()));
}
