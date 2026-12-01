#[repr(C)]
#[derive(Debug, Clone, Copy)]
struct ProdexStringView {
    ptr: *const u8,
    len: usize,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
struct ProdexBytesView {
    ptr: *const u8,
    len: usize,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct ContextTextRowsResult {
    abi_version: i64,
    before_line_count: i64,
    after_line_count: i64,
    before_rows_written: i64,
    key_count: i64,
    after_signal_line_count: i64,
    required_before_rows: i64,
    required_key_capacity: i64,
    required_hash_capacity: i64,
}

const _: () = {
    assert!(std::mem::size_of::<ProdexStringView>() == 2 * std::mem::size_of::<usize>());
    assert!(std::mem::align_of::<ProdexStringView>() == std::mem::align_of::<usize>());
    assert!(std::mem::offset_of!(ProdexStringView, ptr) == 0);
    assert!(std::mem::offset_of!(ProdexStringView, len) == std::mem::size_of::<usize>());
    assert!(std::mem::size_of::<ProdexBytesView>() == 2 * std::mem::size_of::<usize>());
    assert!(std::mem::align_of::<ProdexBytesView>() == std::mem::align_of::<usize>());
    assert!(std::mem::offset_of!(ProdexBytesView, ptr) == 0);
    assert!(std::mem::offset_of!(ProdexBytesView, len) == std::mem::size_of::<usize>());
    assert!(std::mem::size_of::<ContextTextRowsResult>() == 9 * std::mem::size_of::<i64>());
    assert!(std::mem::align_of::<ContextTextRowsResult>() == std::mem::align_of::<i64>());
    assert!(std::mem::offset_of!(ContextTextRowsResult, abi_version) == 0);
    assert!(
        std::mem::offset_of!(ContextTextRowsResult, required_hash_capacity)
            == 8 * std::mem::size_of::<i64>()
    );
};

unsafe extern "C" {
    fn prodex_mojo_text_abi_version() -> i64;
    fn prodex_mojo_text_abi_layout(output: *mut u64, output_count: i64) -> i64;
}

pub const CONTEXT_METADATA_MAX_BYTES: usize = 16_384;
pub const CONTEXT_TEXT_ABI_VERSION: i64 = 1;
pub const CONTEXT_GIT_SEARCH_MAX_BYTES: usize = i64::MAX as usize;
pub const CONTEXT_GIT_SEARCH_DIRECT_MATCH: i64 = 1;
pub const CONTEXT_GIT_SEARCH_JSON_MATCH: i64 = 2;
pub const CONTEXT_GIT_SEARCH_JSON_LINE: i64 = 4;
pub const CONTEXT_GIT_SEARCH_HEADING_PATH: i64 = 8;
pub const CONTEXT_GIT_SEARCH_HEADING_MATCH: i64 = 16;
pub const CONTEXT_OUTPUT_RUST_STRONG: i64 = 1;
pub const CONTEXT_OUTPUT_RUST_LOCATION: i64 = 2;
pub const CONTEXT_OUTPUT_RUST_BACKTRACE: i64 = 4;
pub const CONTEXT_OUTPUT_RUST_EXIT: i64 = 8;
pub const CONTEXT_OUTPUT_RUST_NOISE: i64 = 16;
pub const CONTEXT_OUTPUT_CLIPPY: i64 = 32;
pub const CONTEXT_OUTPUT_DIAGNOSTIC_TARGET: i64 = 64;
pub const CONTEXT_OUTPUT_NOISY_KEY: i64 = 128;
pub const CONTEXT_OUTPUT_FAILURE: i64 = 256;
pub const CONTEXT_OUTPUT_WARNING: i64 = 512;
pub const CONTEXT_OUTPUT_DIAGNOSTIC_SUCCESS: i64 = 1024;
pub const CONTEXT_OUTPUT_DIAGNOSTIC_FAILURE: i64 = 2048;
pub const CONTEXT_OUTPUT_TYPESCRIPT: i64 = 4096;
pub const CONTEXT_OUTPUT_ESLINT: i64 = 8192;
pub const CONTEXT_OUTPUT_EXCEPTION: i64 = 16_384;
pub const CONTEXT_OUTPUT_JUNIT_FAILURE: i64 = 32_768;
static CONTEXT_TEXT_ABI_READY: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
#[path = "context/command_output_ops.rs"]
mod command_output_ops;
pub use command_output_ops::{
    classify_command_output_kind, normalize_command_output, truncate_command_output,
};
pub fn text_abi_version() -> Result<i64, crate::MojoError> {
    let version = unsafe { prodex_mojo_text_abi_version() };
    (version == CONTEXT_TEXT_ABI_VERSION)
        .then_some(version)
        .ok_or(crate::MojoError::AbiMismatch)
}

pub fn text_abi_layout_matches() -> bool {
    let mut mojo = [0_u64; 12];
    let status = unsafe { prodex_mojo_text_abi_layout(mojo.as_mut_ptr(), mojo.len() as i64) };
    let rust = [
        std::mem::size_of::<ProdexStringView>() as u64,
        std::mem::align_of::<ProdexStringView>() as u64,
        std::mem::offset_of!(ProdexStringView, ptr) as u64,
        std::mem::offset_of!(ProdexStringView, len) as u64,
        std::mem::size_of::<ProdexBytesView>() as u64,
        std::mem::align_of::<ProdexBytesView>() as u64,
        std::mem::offset_of!(ProdexBytesView, ptr) as u64,
        std::mem::offset_of!(ProdexBytesView, len) as u64,
        std::mem::size_of::<ContextTextRowsResult>() as u64,
        std::mem::align_of::<ContextTextRowsResult>() as u64,
        std::mem::offset_of!(ContextTextRowsResult, abi_version) as u64,
        std::mem::offset_of!(ContextTextRowsResult, required_hash_capacity) as u64,
    ];
    status == 0 && mojo == rust
}

fn text_abi_is_ready() -> bool {
    *CONTEXT_TEXT_ABI_READY.get_or_init(|| text_abi_version().is_ok() && text_abi_layout_matches())
}

pub const CONTEXT_COMMAND_SUCCESS_CANDIDATE: i64 = 1;
pub const CONTEXT_COMMAND_SHORT_SUCCESS_CANDIDATE: i64 = 2;
pub const CONTEXT_COMMAND_PATH_RELEVANT_SUCCESS: i64 = 4;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContextWatcherLineSemantics {
    pub marker: i64,
    pub state: i64,
    pub failure: bool,
    pub key: Option<String>,
}

pub fn self_test() -> bool {
    normalize_command_output("\x1b[31merror\x1b[0m  \r\n")
        .is_ok_and(|normalized| normalized == "error\n")
}

#[cfg(all(test, feature = "mojo-runtime"))]
#[test]
fn required_context_kernel_self_test_passes() {
    assert!(self_test());
}

#[cfg(all(test, feature = "mojo-runtime"))]
#[path = "context/tests.rs"]
mod text_abi_tests;
