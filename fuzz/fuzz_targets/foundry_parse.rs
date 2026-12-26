#![no_main]
use libfuzzer_sys::fuzz_target;
use suspect::frontend::foundry;

fuzz_target!(|data: &[u8]| {
    if let Ok(src) = std::str::from_utf8(data) {
        let _ = foundry::parse_files(
            &[("src/Contract.sol".to_string(), src.to_string())],
            Some("foundry".to_string()),
        );
    }
});
