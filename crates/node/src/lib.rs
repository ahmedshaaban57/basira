//! Native half of the Node package. `index.js` turns the JSON text into objects.

use basira_core::scan::{Request, scan};
use basira_core::study::whole;
use basira_core::tools;
use napi::bindgen_prelude::AsyncTask;
use napi::{Env, Error, Result, Task};
use napi_derive::napi;
use std::path::PathBuf;

/// Version of Basira.
#[napi]
pub fn version() -> String {
    basira_core::version().to_owned()
}

fn failed(error: impl std::fmt::Display) -> Error {
    Error::from_reason(error.to_string())
}

/// Work done on a background thread, so Node stays responsive.
pub enum Work {
    Scan(PathBuf, Request),
    Blueprint(PathBuf, Request),
    Compare(PathBuf, PathBuf, Request),
    Status(Request),
}

impl Task for Work {
    type Output = String;
    type JsValue = String;

    fn compute(&mut self) -> Result<String> {
        match self {
            Self::Scan(path, request) => {
                serde_json::to_string(&scan(path, request).map_err(failed)?)
            }
            Self::Blueprint(path, request) => {
                serde_json::to_string(&whole::blueprint(path, request).map_err(failed)?)
            }
            Self::Compare(a, b, request) => {
                let settings = request.prepare().map_err(failed)?;
                serde_json::to_string(&whole::compare_paths(a, b, &settings).map_err(failed)?)
            }
            Self::Status(request) => {
                serde_json::to_string(&tools::status(&request.load_config().map_err(failed)?))
            }
        }
        .map_err(failed)
    }

    fn resolve(&mut self, _env: Env, output: String) -> Result<String> {
        Ok(output)
    }
}

fn request(options: &str) -> Result<Request> {
    serde_json::from_str(options).map_err(|e| failed(format!("wrong options: {e}")))
}

#[napi(ts_return_type = "Promise<string>")]
pub fn analyze_file_json(path: String, options: String) -> Result<AsyncTask<Work>> {
    Ok(AsyncTask::new(Work::Scan(path.into(), request(&options)?)))
}

#[napi(ts_return_type = "Promise<string>")]
pub fn tool_status_json(options: String) -> Result<AsyncTask<Work>> {
    Ok(AsyncTask::new(Work::Status(request(&options)?)))
}

#[napi(ts_return_type = "Promise<string>")]
pub fn blueprint_json(path: String, options: String) -> Result<AsyncTask<Work>> {
    let work = Work::Blueprint(path.into(), request(&options)?);
    Ok(AsyncTask::new(work))
}

#[napi(ts_return_type = "Promise<string>")]
pub fn compare_json(a: String, b: String, options: String) -> Result<AsyncTask<Work>> {
    let work = Work::Compare(a.into(), b.into(), request(&options)?);
    Ok(AsyncTask::new(work))
}
