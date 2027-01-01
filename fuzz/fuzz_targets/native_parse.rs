#![no_main]
use libfuzzer_sys::fuzz_target;
use suspect::frontend::native;
use suspect::ir::Framework;

fuzz_target!(|data: &[u8]| {
    if let Ok(src) = std::str::from_utf8(data) {
        let files = [("src/lib.rs".to_string(), src.to_string())];
        let _ = native::parse_files(&files, Framework::Native, None);
        let _ = native::parse_files(&files, Framework::Pinocchio, None);
    }
});
