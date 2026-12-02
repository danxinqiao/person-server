# 后端细则契约

- 表结构与 DDL：按需求定义
- 服务边界：按需求定义
- 版本必须与 `person_web/requirements/<id>/需求总览.md` 的冻结稿一致

## 约定

- JSON 字段一律 camelCase（DTO 加 `#[serde(rename_all = "camelCase")]`）
- 错误响应体固定 `{"error": "<code>", "message": "..."}`
- 认证失败一律 401，不区分原因
