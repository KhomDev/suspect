#![no_main]
use libfuzzer_sys::fuzz_target;
use suspect::frontend::move_lang;

fuzz_target!(|data: &[u8]| {
    if let Ok(src) = std::str::from_utf8(data) {
        let _ = move_lang::parse_files(
            &[("sources/vault.move".to_string(), src.to_string())],
            Some("sui".to_string()),
        );
        let _ = move_lang::parse_files(
            &[("sources/vault.move".to_string(), src.to_string())],
            Some("aptos".to_string()),
        );
    }
});
