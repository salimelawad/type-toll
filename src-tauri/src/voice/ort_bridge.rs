use std::sync::OnceLock;

use ort::environment::Environment;

/// Initializes `ort` by reusing the `OrtGetApiBase` symbol already statically linked
/// into our binary by `sherpa-onnx-sys`. This guarantees a single ONNX Runtime instance
/// with zero duplicate symbols, zero extra binary bloat, and zero external DLLs across
/// Windows x64, macOS ARM64, and Linux.
static ORT_ENV: OnceLock<Result<Environment, String>> = OnceLock::new();

extern "C" {
    fn OrtGetApiBase() -> *const ort::sys::OrtApiBase;
}

pub fn ort_environment() -> Result<&'static Environment, String> {
    let res = ORT_ENV.get_or_init(|| unsafe {
        let base = OrtGetApiBase();
        if base.is_null() {
            return Err("OrtGetApiBase() returned null".into());
        }
        let get_api = (*base).GetApi;
        let api_ptr = get_api(ort::sys::ORT_API_VERSION);
        if api_ptr.is_null() {
            return Err(format!(
                "Linked ONNX Runtime does not support ORT API version {}",
                ort::sys::ORT_API_VERSION
            ));
        }
        let _ = ort::set_api((*api_ptr).clone());
        let env = ort::init()
            .with_name("TypeToll")
            .build()
            .map_err(|e| format!("Failed creating shared ORT environment: {}", e))?;
        tracing::info!(
            "Initialized ort bridge using shared sherpa-onnx ONNX Runtime (API v{})",
            ort::sys::ORT_API_VERSION
        );
        Ok(env)
    });

    match res {
        Ok(env) => Ok(env),
        Err(e) => Err(e.clone()),
    }
}
