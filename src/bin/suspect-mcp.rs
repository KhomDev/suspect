//! `suspect-mcp` stdio server. Scaffold binary.

fn main() -> std::process::ExitCode {
    eprintln!("{}", suspect::banner());
    eprintln!("suspect-mcp: scaffold, no tools registered yet");
    std::process::ExitCode::SUCCESS
}
