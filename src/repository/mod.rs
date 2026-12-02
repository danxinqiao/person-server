//! SQL 唯一执行出口（AGENTS.md §5.5 ②）。
//!
//! **为什么需要这一层**：本方案选 `query_as` 运行时校验，SQL 正确性
//! **没有编译期保护**（`plan_server.md` §4.3）。所有 SQL 经这里执行后，
//! 将来要加耗时日志、慢查询检测、统一超时——**只改这两个函数**。
//!
//! 规则：repository 层**只能**用这里的函数，禁止直接
//! `sqlx::query_as(...).fetch_one(pool)`。
//!
//! SQL 参数一律 `&'static str`（字面量），这既避免了生命周期问题，
//! 也顺带阻断了「运行时拼 SQL」这条路——拼接需要 `String`。

use crate::error::AppError;
use sqlx::{
    FromRow, MySql, MySqlPool,
    mysql::{MySqlArguments, MySqlRow},
    query::QueryAs,
};

/// 在本层绑参的闭包类型别名，避免签名过长。
    Box<dyn FnOnce(QueryAs<'q, MySql, T, MySqlArguments>) -> QueryAs<'q, MySql, T, MySqlArguments>>;

/// 统一执行「期望恰好一行」的查询。
///
/// ```ignore
/// let row: ItemRow = query_one(pool, "SELECT id, title FROM items WHERE id = ?",
///     |q| q.bind(id)).await?;
/// ```
pub(crate) async fn query_one<T, F>(
    pool: &MySqlPool,
    sql: &'static str,
    bind: F,
) -> Result<T, AppError>
where
    T: for<'r> FromRow<'r, MySqlRow> + Send + Unpin,
    F: FnOnce(QueryAs<'static, MySql, T, MySqlArguments>) -> QueryAs<'static, MySql, T, MySqlArguments>,
{
    let query = sqlx::query_as::<_, T>(sql);
    let row = bind(query).fetch_one(pool).await?;
    Ok(row)
}

/// 统一执行「返回多行」的查询。
pub(crate) async fn query_many<T, F>(
    pool: &MySqlPool,
    sql: &'static str,
    bind: F,
) -> Result<Vec<T>, AppError>
where
    T: for<'r> FromRow<'r, MySqlRow> + Send + Unpin,
    F: FnOnce(QueryAs<'static, MySql, T, MySqlArguments>) -> QueryAs<'static, MySql, T, MySqlArguments>,
{
    let query = sqlx::query_as::<_, T>(sql);
    let rows = bind(query).fetch_all(pool).await?;
    Ok(rows)
}
