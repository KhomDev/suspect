#![forbid(unsafe_code)]

pub mod checks;
pub mod cli;
pub mod confirm;
pub mod coverage;
pub mod cpi_contracts;
pub mod diff;
pub mod facts;
pub mod falsify;
pub mod frontend;
pub mod gate;
pub mod generators;
pub mod hypothesis;
pub mod ir;
pub mod map;
pub mod params;
pub mod pretty;
pub mod rank;
pub mod relations;
pub mod render;
pub mod run;
pub mod scan;
pub mod sha256;
pub mod span;
pub mod vocab;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub const CONTRACT_VERSION: &str = "1";

pub fn banner() -> String {
    format!("suspect {VERSION} (contract v{CONTRACT_VERSION}) - in development")
}

#[cfg(test)]
mod tests {
    #[test]
    fn banner_names_the_crate_and_version() {
        let b = super::banner();
        assert!(b.starts_with("suspect "));
        assert!(b.contains(super::VERSION));
        assert!(b.contains("contract v"));
        assert!(b.contains("in development"));
    }
}
