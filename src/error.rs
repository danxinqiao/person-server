//! 错误类型与 HTTP 映射（`plan_server.md` §8）。
//!
//! 分层使用：`thiserror` 定义**对外**错误（可映射状态码）；
//! `anyhow` 用于**内部**链路（带 context），进 `Internal` 时**不把详情返给客户端**。

use crate::response::ErrorBody;
use axum::http::StatusCode;
use axum::{
    Json,
    response::{IntoResponse, Response},
};

/// 应用错误。所有 handler 返回 `Result<_, AppError>`。
#[derive(Debug, thiserror::Error)]
pub enum AppError {
    /// 认证失败。**一律 401，不区分原因**（§7.5 易错点③）
    #[error("unauthorized")]
    Unauthorized,

    /// 资源不存在。**越权时也用 404**，避免泄露「该资源存在」（AGENTS.md §5.4 ④）
    #[error("not found")]
    NotFound,

    /// 请求参数不合法
    #[error("bad request: {0}")]
    BadRequest(String),

    /// 数据库错误。详情只进日志，不返给客户端
    #[error("database error")]
    Database(#[from] sqlx::Error),

    /// 内部错误。详情只进日志，不返给客户端
    #[error("internal error")]
    Internal(#[from] anyhow::Error),
}

impl AppError {
    /// 机器可读的错误码（与 `ErrorBody.error` 对应）
    fn code(&self) -> &'static str {
        match self {
            Self::Unauthorized => "unauthorized",
            Self::NotFound => "not_found",
            Self::BadRequest(_) => "bad_request",
            Self::Database(_) | Self::Internal(_) => "internal_error",
        }
    }

    /// 对外暴露的说明。**Database / Internal 一律给通用文案**（§8.1）
    fn public_message(&self) -> String {
        match self {
            Self::BadRequest(detail) => detail.clone(),
            Self::Unauthorized => "认证失败".to_string(),
            Self::NotFound => "资源不存在".to_string(),
            Self::Database(_) | Self::Internal(_) => "服务内部错误".to_string(),
        }
    }

    /// HTTP 状态码
    fn status(&self) -> StatusCode {
        match self {
            Self::Unauthorized => StatusCode::UNAUTHORIZED,
            Self::NotFound => StatusCode::NOT_FOUND,
            Self::BadRequest(_) => StatusCode::BAD_REQUEST,
            // ★ 内部错误对外一律 500，不泄露细节
            Self::Database(_) | Self::Internal(_) => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        // ★ 只在最外层记一次（AGENTS.md §5.4 ⑦）
        //   内层用 `?` 上抛，不各自打日志
        if matches!(self, Self::Database(_) | Self::Internal(_)) {
            tracing::error!(error = ?self, "请求处理失败");
        }

        let body = ErrorBody {
            error: self.code(),
            message: self.public_message(),
        };
        (self.status(), Json(body)).into_response()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unauthorized_is_401() {
        assert_eq!(AppError::Unauthorized.status(), StatusCode::UNAUTHORIZED);
    }

    #[test]
    fn not_found_is_404() {
        assert_eq!(AppError::NotFound.status(), StatusCode::NOT_FOUND);
    }

    /// ★ 内部错误不得把详情返给客户端（§8.1）
    #[test]
    fn internal_error_hides_detail() {
        let err = AppError::Internal(anyhow::anyhow!("connection pool exhausted: host=10.0.0.5"));
        let msg = err.public_message();
        assert!(!msg.contains("10.0.0.5"), "内部详情泄露到响应体: {msg}");
        assert_eq!(msg, "服务内部错误");
    }

    /// ★ 越权用 404 而非 403（AGENTS.md §5.4 ④）
    #[test]
    fn forbidden_resource_maps_to_404_not_403() {
        assert_eq!(AppError::NotFound.status(), StatusCode::NOT_FOUND);
        assert_ne!(AppError::NotFound.status(), StatusCode::FORBIDDEN);
    }
}
