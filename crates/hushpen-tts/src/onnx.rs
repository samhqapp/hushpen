//! The ONNX Runtime library that sherpa-onnx links. The worker only reads its version, for
//! `--check-runtime`.

use std::path::Path;

/// The version of the ONNX Runtime library at `library`, such as `1.28.2`. Its build string
/// does not hold it, so it is read from the C API.
#[allow(unsafe_code)]
pub fn version(library: &Path) -> Result<String, String> {
    #[repr(C)]
    struct ApiBase {
        _get_api: unsafe extern "C" fn(u32) -> *const std::ffi::c_void,
        get_version_string: unsafe extern "C" fn() -> *const std::ffi::c_char,
    }
    let failed = |problem: String| format!("cannot read the ONNX Runtime version: {problem}");
    // SAFETY: OrtGetApiBase takes nothing and returns a pointer to a static OrtApiBase, whose
    // fields are GetApi and GetVersionString in this order (onnxruntime_c_api.h). The version
    // is a static NUL-terminated string, copied before the library handle is dropped.
    unsafe {
        let opened =
            libloading::Library::new(library).map_err(|error| failed(error.to_string()))?;
        let api_base: libloading::Symbol<unsafe extern "C" fn() -> *const ApiBase> = opened
            .get(b"OrtGetApiBase\0")
            .map_err(|error| failed(error.to_string()))?;
        let base = api_base();
        if base.is_null() {
            return Err(failed("the library has no API".into()));
        }
        let text = ((*base).get_version_string)();
        if text.is_null() {
            return Err(failed("the library gave none".into()));
        }
        Ok(std::ffi::CStr::from_ptr(text)
            .to_string_lossy()
            .into_owned())
    }
}
