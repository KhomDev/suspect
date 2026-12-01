//! `suspect` CLI. Scaffold binary: prints the banner until the real command
//! tree lands. See `src/cli/` for the implemented commands.

fn main() -> std::process::ExitCode {
    println!("{}", suspect::banner());
    std::process::ExitCode::SUCCESS
}
