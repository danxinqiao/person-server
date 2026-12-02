//! person-server 库入口。
//!
//! 把逻辑放进 lib 而不是全塞 main.rs，好处是集成测试可以直接
//! `use person_server::...`，不必启动进程。

pub mod error;
pub mod response;
