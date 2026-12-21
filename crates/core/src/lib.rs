//! Basira's first-look engine. It only ever reads files; it never runs them.

/// Version of the JSON report layout.
pub const SCHEMA_VERSION: &str = "basira.report/1";

/// Version of Basira itself.
pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_and_schema_are_set() {
        assert_eq!(version(), "0.1.0");
        assert_eq!(SCHEMA_VERSION, "basira.report/1");
    }
}
