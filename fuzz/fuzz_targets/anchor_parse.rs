#![no_main]
use libfuzzer_sys::fuzz_target;
use suspect::frontend::anchor;

fuzz_target!(|data: &[u8]| {
    if let Ok(src) = std::str::from_utf8(data) {
        let _ = anchor::parse_files(&[("src/lib.rs".to_string(), src.to_string())], None);
    }
});
