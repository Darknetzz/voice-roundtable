//! The checks, run from a console with no window: `--selftest`, `--say`, `--hear`, `--live`.
//! Built as `roundtable-check`; the app itself, `roundtable`, is in `tauri/`.

use roundtable::check;
use roundtable::config::Config;

fn main() -> anyhow::Result<()> {
    // Started by a seat's CLI to serve the project tools.
    if roundtable::project::serve_if_asked() || roundtable::web::read_if_asked() {
        return Ok(());
    }
    let mut args = std::env::args().skip(1);
    let mode = args.next().unwrap_or_default();
    check::run(&mode, &Config::load()?, args.collect())
}
