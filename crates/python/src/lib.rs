use pyo3::prelude::*;

/// Native half of the `basira` Python package.
#[pymodule]
mod _native {
    use super::*;

    /// Version of Basira.
    #[pyfunction]
    fn version() -> &'static str {
        basira_core::version()
    }
}
