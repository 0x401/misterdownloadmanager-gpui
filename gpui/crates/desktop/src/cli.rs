//! The GPUI build's command line. Upstream's commands are reused unchanged;
//! only the data folder is ours, so the launcher finds this build's running
//! app and its list rather than the egui program's.

use std::process::ExitCode;

fn main() -> ExitCode {
    mdm_ipc::set_data_dir(mdm_core::store::data_dir());
    mdm_cli::main(std::env::args_os().skip(1).collect())
}
