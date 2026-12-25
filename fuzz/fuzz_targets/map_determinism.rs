#![no_main]
use libfuzzer_sys::fuzz_target;
use suspect::frontend::{anchor, native};
use suspect::ir::{Framework, Program};
use suspect::map;

fn render(program: &Program) -> (String, String) {
    let m = map::build(program);
    (map::text(&m), map::json(&m).expect("map JSON serialises"))
}

fuzz_target!(|data: &[u8]| {
    let Some((&selector, rest)) = data.split_first() else {
        return;
    };
    let Ok(src) = std::str::from_utf8(rest) else {
        return;
    };
    let files = [("src/lib.rs".to_string(), src.to_string())];
    let parse = || -> Program {
        match selector % 3 {
            0 => anchor::parse_files(&files, None),
            1 => native::parse_files(&files, Framework::Native, None),
            _ => native::parse_files(&files, Framework::Pinocchio, None),
        }
    };
    let (text_a, json_a) = render(&parse());
    let (text_b, json_b) = render(&parse());
    assert_eq!(text_a, text_b, "map text differs across two runs");
    assert_eq!(json_a, json_b, "map JSON differs across two runs");
    assert!(
        json_a.contains("\"schema\": \"suspect.map/v1\""),
        "map JSON does not declare suspect.map/v1"
    );
});
