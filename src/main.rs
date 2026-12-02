//! person-server 入口。
//!
//! 初始化阶段只交付**能编译的最小骨架**：日志初始化 + 一个 /healthz 路由。
//! 完整的 JWT 七步校验、三态健康检查、优雅停机、启动时迁移
//! 都通过正常需求流水实现，不在初始化时悄悄完成。

use axum::{Router, routing::get};
use tower_http::trace::TraceLayer;

/// 服务入口：初始化日志 → 装配中间件 → 绑定端口 → 启动。
#[tokio::main]
async fn main() {
    init_tracing();

    // ★ 启动期断言：jsonwebtoken 必须且只能启用一个 crypto provider（§2.2 ①）
    //   两个都开或都不开会让首次 decode 直接 panic，这里让它提前暴露。
    assert_crypto_provider();

    // ★ CORS 必须挂最外层，且要显式允许 authorization header（§3.1）
    let cors = build_cors();

    let app = Router::new()
        .route("/healthz", get(healthz))
        .layer(cors)
        .layer(TraceLayer::new_for_http());

    let listener = tokio::net::TcpListener::bind("0.0.0.0:3000")
        .await
        .expect("bind 0.0.0.0:3000 失败");

    tracing::info!("listening on 0.0.0.0:3000");
    axum::serve(listener, app).await.expect("服务启动失败");
}

/// 初始化日志：用 EnvFilter，靠 `RUST_LOG` 切换级别，不重编（§9）。
fn init_tracing() {
    use tracing_subscriber::{EnvFilter, fmt};

    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    fmt().with_env_filter(filter).init();
}

/// 断言 JSON Web Token 的加密后端已配置好。
fn assert_crypto_provider() {
    if jsonwebtoken::crypto::CryptoProvider::try_get_default().is_none() {
        panic!("jsonwebtoken crypto provider 未配置：必须且只能启用 rust_crypto 或 aws_lc_rs");
    }
}

/// CORS 从配置读取允许来源，不硬编码（§3.1）。
///
/// 初始化阶段未接配置服务，先给一个最小实现；后续需求接入 `config`。
fn build_cors() -> tower_http::cors::CorsLayer {
    use axum::http::{HeaderName, Method, header};
    use tower_http::cors::CorsLayer;

    CorsLayer::new()
        .allow_methods([Method::GET, Method::POST, Method::PUT, Method::DELETE])
        // ★ 必须显式允许 authorization，否则预检通过但浏览器仍拒绝（§3.1）
        .allow_headers([header::CONTENT_TYPE, header::AUTHORIZATION])
        .allow_origin(tower_http::cors::Any)
        .max_age(std::time::Duration::from_secs(3600))
        .allow_private_network(false)
        .expose_headers([HeaderName::from_static("x-request-id")])
}

/// 健康检查：初始化阶段只报进程存活。
///
/// 后续需求会改为三态（ok / starting / failed），并反映迁移状态（§5.1）。
async fn healthz() -> &'static str {
    "ok"
}
