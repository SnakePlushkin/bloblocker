//! Minimal native bridge; Python's public API calls the same Rust IPC client.
use pyo3::{exceptions::PyRuntimeError, prelude::*};
#[pyfunction]
fn call(method: String, params: String, token: Option<String>) -> PyResult<String> {
    let params: serde_json::Value = serde_json::from_str(&params)
        .map_err(|_| PyRuntimeError::new_err("invalid_argument: Invalid JSON parameters"))?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| PyRuntimeError::new_err("internal: Runtime unavailable"))?;
    let result = runtime.block_on(async {
        let token = match token {
            Some(t) => t,
            None => blob_client::token()?,
        };
        let mut client = blob_client::Client::connect(&token, true).await?;
        client.call(&method, params).await
    });
    serde_json::to_string(&match result {
        Ok(value) => serde_json::json!({"result":value}),
        Err(error) => serde_json::json!({"error":error}),
    })
    .map_err(|_| PyRuntimeError::new_err("internal: Serialization failed"))
}
#[pymodule]
fn _native(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(call, m)?)?;
    Ok(())
}
