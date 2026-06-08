//! 探针：确认 worksy_backend 作为 lib crate 可被集成测试 use，且 build_app 签名正确。
use worksy_backend::{build_app, state::AppState};

#[test]
fn build_app_is_callable_signature() {
    let _f: fn(AppState) -> axum::Router = build_app;
}
