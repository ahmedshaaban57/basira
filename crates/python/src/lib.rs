use basira_core::Error;
use basira_core::scan::{Request, scan};
use basira_core::study::whole;
use pyo3::exceptions::{PyOSError, PyValueError};
use pyo3::prelude::*;
use std::path::PathBuf;

fn failed(error: Error) -> PyErr {
    match error {
        // Keeps the exact kind, such as FileNotFoundError or PermissionError.
        Error::Read { ref source, .. } => {
            let text = error.to_string();
            std::io::Error::new(source.kind(), text).into()
        }
        Error::NotAFile(_) => PyOSError::new_err(error.to_string()),
        Error::Config(_) => PyValueError::new_err(error.to_string()),
    }
}

fn request(options: &str) -> PyResult<Request> {
    serde_json::from_str(options).map_err(|e| PyValueError::new_err(format!("wrong options: {e}")))
}

fn text(value: &impl serde::Serialize) -> PyResult<String> {
    serde_json::to_string(value).map_err(|e| PyValueError::new_err(e.to_string()))
}

/// Native half of the `basira` Python package. `__init__.py` turns the JSON
/// text into dictionaries.
#[pymodule]
mod _native {
    use super::*;

    /// Version of Basira.
    #[pyfunction]
    fn version() -> &'static str {
        basira_core::version()
    }

    #[pyfunction]
    fn analyze_file_json(py: Python<'_>, path: PathBuf, options: &str) -> PyResult<String> {
        let request = request(options)?;
        // Other Python threads keep running during the scan.
        text(&py.detach(|| scan(&path, &request)).map_err(failed)?)
    }

    /// How different two files are, from their TLSH fingerprints: 0 is the closest.
    #[pyfunction]
    fn tlsh_distance(a: &str, b: &str) -> PyResult<u32> {
        basira_core::hashes::tlsh_distance(a, b)
            .ok_or_else(|| PyValueError::new_err("not a TLSH fingerprint"))
    }

    #[pyfunction]
    fn tool_status_json(py: Python<'_>, options: &str) -> PyResult<String> {
        let config = request(options)?.load_config().map_err(failed)?;
        text(&py.detach(|| basira_core::tools::status(&config)))
    }

    #[pyfunction]
    fn blueprint_json(py: Python<'_>, path: PathBuf, options: &str) -> PyResult<String> {
        let request = request(options)?;
        text(
            &py.detach(|| whole::blueprint(&path, &request))
                .map_err(failed)?,
        )
    }

    #[pyfunction]
    fn compare_json(py: Python<'_>, a: PathBuf, b: PathBuf, options: &str) -> PyResult<String> {
        let settings = request(options)?.prepare().map_err(failed)?;
        text(
            &py.detach(|| whole::compare_paths(&a, &b, &settings))
                .map_err(failed)?,
        )
    }
}
