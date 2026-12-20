#[cfg(windows)]
mod probe;

#[cfg(windows)]
fn main() -> anyhow::Result<()> {
    probe::run()
}

#[cfg(not(windows))]
fn main() {
    eprintln!("The project browser P0 probe currently requires Windows.");
    std::process::exit(1);
}
