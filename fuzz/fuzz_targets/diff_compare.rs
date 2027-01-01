#![no_main]
use libfuzzer_sys::fuzz_target;
use suspect::diff::{self, Source};
use suspect::frontend::anchor;

fuzz_target!(|data: &[u8]| {
    let Some((&percent, rest)) = data.split_first() else {
        return;
    };
    let Ok(text) = std::str::from_utf8(rest) else {
        return;
    };
    let mut cut = text.len() * usize::from(percent % 101) / 100;
    while !text.is_char_boundary(cut) {
        cut -= 1;
    }
    let version = |source: String| anchor::parse_files(&[("src/lib.rs".to_string(), source)], None);
    let whole = version(text.to_string());
    let part = version(text[..cut].to_string());
    let compare = |old, new| {
        let found = diff::build(
            &Source {
                label: "old",
                program: old,
            },
            &Source {
                label: "new",
                program: new,
            },
        )
        .expect("both versions use the same framework");
        (
            diff::json(&found).expect("the diff serialises"),
            found.changes.len(),
        )
    };
    assert_eq!(compare(&whole, &whole).1, 0, "a version differs from itself");
    assert_eq!(compare(&whole, &part), compare(&whole, &part));
});
