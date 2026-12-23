//! The same program as `otherworld`, built without a console window. Windows starts this one
//! at login, so no black window opens. On other systems there is no difference.
#![cfg_attr(windows, windows_subsystem = "windows")]

use std::process::ExitCode;

fn main() -> ExitCode {
    otherworld::run()
}
