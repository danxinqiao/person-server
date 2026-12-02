//! 集成测试冒烟：验证测试链路本身是通的。
//!
//! 这里只测不依赖数据库的部分（`AppError` 的 HTTP 映射）。
//! L3 集成测试需要 MySQL，只能在 CI 跑（plan_server.md §1.1）。

use person_server::error::AppError;

/// 认证失败必须是 401，不能是 403。
///
/// 403 会泄露「这个 token 本身合法」，帮攻击者确认身份有效
/// （plan_server.md §7.5 易错点③）。
#[test]
fn unauthorized_maps_to_401() {
    use axum::http::StatusCode;
    use axum::response::IntoResponse;

    let res = AppError::Unauthorized.into_response();
    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
}

/// 越权访问必须返回 404 而不是 403，避免泄露资源存在性。
#[test]
fn forbidden_maps_to_404() {
    use axum::http::StatusCode;
    use axum::response::IntoResponse;

    let res = AppError::NotFound.into_response();
    assert_eq!(res.status(), StatusCode::NOT_FOUND);
}
