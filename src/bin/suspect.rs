//! `suspect` CLI entry point. See `src/cli.rs` for the command tree.

fn main() -> std::process::ExitCode {
    suspect::cli::main_entry()
}
