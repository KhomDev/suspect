#![no_main]
use libfuzzer_sys::fuzz_target;
use suspect::frontend::vyper;

fuzz_target!(|data: &[u8]| {
    if let Ok(src) = std::str::from_utf8(data) {
        let _ = vyper::parse_files(
            &[("src/contract.vy".to_string(), src.to_string())],
            Some("moccasin".to_string()),
        );
    }
});
