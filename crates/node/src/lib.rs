use napi_derive::napi;

/// Version of Basira.
#[napi]
pub fn version() -> String {
    basira_core::version().to_owned()
}
