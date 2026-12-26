#![no_main]
use libfuzzer_sys::fuzz_target;
use suspect::frontend::cosmwasm;

fuzz_target!(|data: &[u8]| {
    if let Ok(src) = std::str::from_utf8(data) {
        let _ = cosmwasm::parse_files(
            &[("src/contract.rs".to_string(), src.to_string())],
            Some("cosmwasm".to_string()),
        );
    }
});
