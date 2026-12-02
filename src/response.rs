//! 统一响应出口（AGENTS.md §5.5 ①）。
//!
//! **所有 handler 的成功返回都必须经 `ApiResponse<T>`**，不允许直接返回 `Json<T>`。
//! 这样将来要加响应头、改时间格式、统一包一层 `{data: ...}`，只改这一处。

use axum::http::StatusCode;
use axum::{
    Json,
    response::{IntoResponse, Response},
};
use serde::Serialize;

/// 成功响应。失败走 `crate::error::AppError`。
#[derive(Debug)]
pub enum ApiResponse<T> {
    /// 200 OK
    Ok(T),
    /// 201 Created
    Created(T),
    /// 204 No Content
    NoContent,
}

impl<T> IntoResponse for ApiResponse<T>
where
    T: Serialize,
{
    fn into_response(self) -> Response {
        match self {
            Self::Ok(payload) => (StatusCode::OK, Json(payload)).into_response(),
            Self::Created(payload) => (StatusCode::CREATED, Json(payload)).into_response(),
            Self::NoContent => StatusCode::NO_CONTENT.into_response(),
        }
    }
}

/// 统一错误响应体：`{"error": "<code>", "message": "..."}`（`plan_server.md` §8.1）。
///
/// 前端按 `error` 字段分支，**不得**依赖 `message` 做逻辑判断。
#[derive(Debug, Serialize)]
pub struct ErrorBody {
    /// 机器可读的错误码，如 `unauthorized` / `not_found`
    pub error: &'static str,
    /// 给人看的说明；**不包含内部详情**（§8.1）
    pub message: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_body_serializes_camel_case_shape() {
        let body = ErrorBody {
            error: "not_found",
            message: "资源不存在".to_string(),
        };
        let json = serde_json::to_string(&body).expect("序列化失败");
        assert_eq!(json, r#"{"error":"not_found","message":"资源不存在"}"#);
    }
}
