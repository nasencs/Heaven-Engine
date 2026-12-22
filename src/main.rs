//! The desktop executable. Everything lives in the library (`lib.rs`), which a platform without
//! executables (Android loads a shared library) can start in its own way.

fn main() {
    heaven_engine::run_desktop();
}
