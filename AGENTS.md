# AGENTS.md — person-server

> **这是本仓 agent 的第一读物。** 每次进入本仓开工前，先完整读一遍本文件。
> 规则冲突时的优先级：**本文件 > `be-*` skill > `plan_server.md` > `plan_team.md`**（编码层越具体越优先；流程层仍以 `plan_team.md` 为准）。
> 编写日期：2026-12-02

---

## 0. ★ 必读一屏（只有这 19 条会被逐条审核，其余章节按需查阅）

1. **分层**：Handler 不写 SQL、Service 不持 `Pool`、Repository 不写业务判断。
2. **跨端字段**：每个 Request/Response DTO 必须加 `#[serde(rename_all = "camelCase")]`；Rust 内部保持 `snake_case`。
3. **可见性最小**：默认**不写 `pub`**；依次考虑 `fn` → `pub(super)` → `pub(crate)` → `pub`。禁止为了让代码编译而随手 `pub`。
4. **SQL 只能参数绑定**：**禁止 `format!` / 字符串拼接进 SQL**；动态排序 / 列名必须走**白名单**。
5. **禁止 N+1**：不得在循环内执行 SQL；列表接口必须一次查完（或用一次 `IN (...)`）。
6. **输入校验在 handler 入口**：长度、范围、格式、必填；**区分「字段缺失」与「显式 null」**。
7. **分页必须封顶**：`limit` 有上限常量（`MAX_PAGE_SIZE`），超限按约定截断或返回 400，**不得原样透传**。
8. **越权校验**：按 id 操作资源时必须确认它属于当前 `sub`（认证≠授权）。
9. **多写必须事务**：跨表 / 多次写放在 **service 层**事务里，不得半成功。
10. **复用三条件**：第三次出现、**变化方向一致**、**不跨层**。不满足就不抽。
11. **社区惯例优先**：`rustfmt` 默认、RFC 430 命名、RFC 9110 状态码语义。**偏离必须在本文记录原因。**
12. **标识符必须是英文**，禁止拼音（`yonghu` ✗ → `user` ✓）。
13. **结构体每个字段必须有中文注释**；**枚举/状态码要写出每个值的含义**。
14. **禁止魔法数字**：`if status == 1` ✗，用枚举或常量。
15. **禁止 `unsafe`**（本项目应一次都用不上），确需使用须在开发文档说明并过审核 A。
16. **两个唯一出口**：成功响应走 `ApiResponse<T>`（不用裸 `Json<T>`）；SQL 走 `repository/mod.rs` 的 `query_one/query_many`。
17. **共用工具放 `src/util/`**，不允许 handler 与 service 互相 `use` 对方的函数。
18. **时间一律 UTC 存储**，只在展示时转本地。
19. **不确定就停**：该不该抽、该不该加依赖、要不要偏离惯例 → **退回编排者**，不要自己拍板。

> 下面各章是这 12 条的展开与例外。**读不完没关系，上面 12 条必须做到。**
>
> **章节地图**：§2–§6 是编码主干（必看）；**§5.1–§5.4 是 P0**；**§12 是 P1（AI 通病）**；**§13 是 P2（惯例细节）**。§6–§11 是流程与记录。

---

## 1. 这是什么仓

person-server 是**个人网站的后端 API 服务**。

| 项 | 内容 |
|---|---|
| 语言 | Rust（stable ≥ 1.88，**edition 2024**） |
| Web | Axum 0.8.9 + tokio 1.54 |
| 数据库 | MySQL 8.0 + sqlx 0.8.6（**`query_as`** 运行时校验） |
| 认证 | Supabase **只签发票**，本仓**静态公钥本地验签** |
| 构建目标 | `x86_64-unknown-linux-musl` 静态二进制 |
| CI | `verify`（fmt + clippy + check + migrate + test）+ `build-musl` |

**详细技术决策见 `plan_server.md`**（本文件不重复架构理由，只定「怎么写」）。

---

## 2. 目录与分层

```
src/
├── main.rs          # 配置 → 池 → 迁移 → 路由 → 监听（含 graceful shutdown）
├── config.rs        # env 读取与校验（启动期 fail fast）
├── state.rs         # AppState { pool, config, keys }
├── error.rs         # AppError + IntoResponse
├── auth/
│   ├── middleware.rs    # ★ 七步验签契约
│   └── context.rs       # AuthContext { sub }
├── router.rs        # 路由装配（公共/受保护分组）
├── handler/         # HTTP 层：只做提取 + 调 service + 组装响应
├── service/         # 业务逻辑：不碰 SQL 细节
├── repository/      # 纯 SQL：唯一执行 SQL 的地方
└── model/           # 领域结构体 + DTO
```

### ★ 分层铁律（审核必查）

| 层 | 只能做 | 禁止 |
|---|---|---|
| **Handler** | 参数提取 + 调 `service` + 组装响应 | **不写 SQL**、不做业务判断 |
| **Service** | 业务编排 | **不写 SQL 细节**、**不直接持 `Pool`** |
| **Repository** | 纯 SQL，返回领域结构体 | **不写业务判断** |

**所有 handler 返回 `Result<Json<T>, AppError>`**。

---

## 3. 跨端命名边界（★ 最容易出 bug 的一条）

数据流经四个命名域，**每一层的规则必须严格照做**：

| 层 | 风格 | 例 | 靠什么保证 |
|---|---|---|---|
| MySQL 列 / 表 | `snake_case`，表名**复数** | `created_at` / `items` | 迁移文件人工写 |
| Rust 内部（model / repository 行结构） | `snake_case`，与列名**完全一致** | `created_at` | sqlx 默认映射，**不加** `#[sqlx(rename)]` |
| **API 出站（Response DTO）** | **`camelCase`** | `createdAt` | **每个 Response DTO 必须加 `#[serde(rename_all = "camelCase")]`** |
| 前端 TS 类型 | `camelCase` | `createdAt` | 从 OpenAPI 生成，前端不手写 |

### ★ 这条必须真的做，不能只写文档

```rust
// ✅ 正确
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemResponse {
    pub id: u64,
    pub created_at: OffsetDateTime,   // 出站 JSON 自动变成 "createdAt"
    pub is_active: bool,              // 出站自动变成 "isActive"
}

// ❌ 错误：忘了 rename_all → 输出 created_at → 前端类型对不上
#[derive(Debug, Serialize)]
pub struct ItemResponse {
    pub created_at: OffsetDateTime,
}
```

**入站 Request DTO 同样加**：

```rust
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateItemRequest {
    pub title: String,
    pub is_active: bool,
}
```

> **为什么内外两套命名**：DB 用 snake_case 是 SQL 惯例；JSON 用 camelCase 是 JS 惯例。前端类型从 OpenAPI 生成，若后端输出 snake_case，生成物与手写消费代码都会别扭且易错。**代价是要维护「行结构 + DTO」两套 struct，但这是标准做法且能隔离 DB 与 API 演进。**

---

## 4. 命名规范

### 4.1 通用禁令（clippy 管不到的语义层）

| 禁止 | 应改为 |
|---|---|
| ❌ 前缀式命名 `m_user` / `strName` / `g_count` | `user` / `name` / `count` |
| ❌ 缩写（除公认：`id` `url` `http` `db` `api`） | 全拼 |
| ❌ 上下文重复 `item_repository.get_item_by_id` | `repository.find_by_id` |
| ❌ 无信息量词 `Manager` `Helper` `Util` `Processor` `Handler2` | 说清它到底负责什么 |
| ❌ 单字母变量（循环下标 `i`、闭包 `x` 除外） | 有意义的词 |
| ❌ **拼音命名** `yonghu` / `huoqu_liebiao` / `shijian` | 英文 `user` / `list_items` / `timestamp` |

### 4.1.1 ★ 标识符必须是英文（禁止拼音）

**AI 最容易在这里犯错且不自知**——会把中文需求直接音译成拼音。

```rust
// ❌ 拼音
fn huoqu_yonghu_liebiao() {}
struct YongHu { mingzi: String, nianling: u32 }
let shifou_qiyong = true;

// ✅ 英文
fn list_users() {}
struct User { name: String, age: u32 }
let is_enabled = true;
```

| 场景 | 做法 |
|---|---|
| 中文需求里的概念 | **先翻译成英文**再命名；不确定的问 leader 或查术语表 |
| 已收录的领域词 | 用业界通行英文（`auth` / `invoice` / `dashboard`），不自造 |
| 实在没有对应英文 | 用描述性英文短句（`pending_review_count`），**不用拼音** |
| 注释 | **中文**（见 §6）；但**标识符一律英文** |

**审核怎么查**：`grep -rnE "[a-z]+_[a-z]+" src/ | grep -iE "(yonghu|huoqu|shuju|liebiao|zhuangtai|shijian|mingzi|chaxun|baocun)"` 应为 0。

### 4.2 各层命名表

| 对象 | 规则 | 例 |
|---|---|---|
| **Handler 函数** | `<动词>_<资源复数>` | `list_items` / `create_item` / `get_item` / `update_item` / `delete_item` |
| **Repository 方法** | **固定动词表**：`find_by_id` / `list` / `insert` / `update` / `delete` / `count` | — |
| **Service 方法** | 业务动词，说清做了什么 | `register_item` / `recalc_total`（不是 `do_xxx` / `handle_xxx` / `process_xxx`） |
| **Request DTO** | `<动词><资源>Request` | `CreateItemRequest` / `UpdateItemRequest` |
| **Response DTO** | `<资源>Response` / `<资源>ListResponse` | `ItemResponse` / `ItemListResponse` |
| **领域模型** | 名词**单数**，无后缀 | `Item`（不是 `ItemModel` / `ItemEntity` / `ItemDo`） |
| **错误变体** | 名词短语，不加 `Error` 后缀（枚举名已有） | `AppError::NotFound`（不是 `Error1` / `E_NOT_FOUND`） |
| **布尔字段 / 变量** | `is_` / `has_` / `can_` / `should_` 前缀 | `is_active`（不是 `active`） |
| **常量** | `SCREAMING_SNAKE_CASE` | `MAX_PAGE_SIZE` |
| **生命周期** | 单字母按序 `'a` `'b`；具名用 `'conn` `'req` | — |

### 4.3 文件名组织（★ 三层同名）

```
src/handler/items.rs        # 资源复数
src/service/items.rs        # 与 handler 同名
src/repository/items.rs     # 与 handler 同名
src/model/item.rs           # 单数（领域模型）
```

**规则**：`handler` / `service` / `repository` 三层的**文件名必须完全一致**（用**资源复数**），`model` 用**单数**。
这样按名字就能找到整条链路；不一致视为违反分层。

### 4.4 ★ 共用工具函数的位置

**一旦决定抽成共用函数，就必须放到 `src/util/`，禁止散落在某个 handler / service 里被别处 `use` 进来。**

| 位置 | 放什么 | 例 |
|---|---|---|
| `src/util/` | 与业务无关的通用工具 | 时间格式化、字符串规范化、分页参数解析 |
| `src/model/` | 领域结构体与 DTO | `Item` / `ItemResponse` |
| `src/error.rs` | 错误类型 | `AppError` |
| `src/response.rs` | 统一响应封装（见 §5.5） | `ApiResponse<T>` |

```rust
// ❌ 散落在 handler 里，被别处 use 进来
// src/handler/items.rs
pub fn normalize_title(s: &str) -> String { ... }
// src/service/users.rs
use crate::handler::items::normalize_title;   // ← 反向依赖，破坏分层

// ✅ 提到 util
// src/util/text.rs
pub(crate) fn normalize_title(s: &str) -> String { ... }
```

**两条规则同时成立**：

1. **该不该抽** → 按 §5.2 的三条件判（第三次出现 / 变化方向一致 / 不跨层）
2. **抽了放哪** → **必须 `src/util/`**，不得留在原处被跨层引用

> 二者不矛盾：前者管「该不该有」，后者管「有了放哪」。
> **特别注意**：`handler` 与 `service` 之间**不允许互相 `use` 对方的函数**（`handler::x` 被 `service` 引用是最典型的分层破坏）。

**反向依赖自检**：`grep -rn "use crate::handler\|use crate::service" src/repository/ src/service/` —— `service` 引用 `handler` 的应为 0。

---

## 5. 代码质量禁令

| 禁止 | 说明 |
|---|---|
| ❌ `unwrap()` / `expect()` 在**请求处理路径** | init、启动期、测试里可以用 |
| ❌ `unsafe` | **本项目应一次都用不上**，见 §5.0 |
| ❌ 为绕过借用检查器而 `clone()` | 先问能不能改借用 / 改所有权设计 |
| ❌ 裸 `SELECT *` | 显式列名（`query_as` 无编译期列校验，更不能偷懒） |
| ❌ 无编号的 `TODO` | 必须 `// TODO(<需求编号>): 说明` |
| ❌ 在 `async fn` 里跨 `await` 持 `std::sync::Mutex` | 用 `tokio::sync::Mutex` |
| ❌ `panic!` / `todo!()` / `unimplemented!()` 进入合并代码 | — |
| ❌ 混用 ORM | SQL 访问方式全库统一为 `query_as` |
| ❌ 提交 `.sqlx/` 目录或手写它 | 本仓**不设**该目录 |
| ❌ 为了让代码编译而随手加 `pub` | 见 §5.1 |
| ❌ `#[allow(dead_code)]` 掩盖问题 | 死代码直接删；确实预留的要写 `TODO(编号)` |
| ❌ 注释掉的代码 | 直接删，git 里有历史 |

---

### 5.0 ★ `unsafe`：默认禁止，且有判据

**规定：禁止 `unsafe`。本项目**应一次都用不上**。**

理由很具体：Axum + sqlx + tokio 全是安全抽象，本项目**无 C 依赖**（连 `aws_lc_rs` 都因编译链被避开，改用纯 Rust 的 `rust_crypto`），**无裸指针需求**。

**当你想用 `unsafe` 时，先看这张表——99% 是想错了**：

| 想用的理由 | 真实原因 | 正确做法 |
|---|---|---|
| 为了性能 | 几乎总是过早优化 | 先 profiling；大概率不需要 |
| 绕过借用检查器 | 数据结构设计不适应 | 改设计（`Rc`/`Arc`/索引/`RefCell`） |
| 调用 C 库（FFI） | **唯一正当理由** | 但本项目无 C 依赖 |

**万一确需使用**，四条同时满足才允许提交：

1. 开发文档写明：**为什么安全抽象无法实现**（不是「性能更好」这类模糊理由）
2. 代码里有 **`/// SAFETY:` 注释**，逐条说明为什么这段不破坏内存安全
3. **必须有测试覆盖该段**（`unsafe` 代码不可靠人工 review）
4. **经审核 A 判定通过**——不是自己说了算

```rust
// 若真要写，必须长这样：
/// SAFETY: `ptr` 由本函数内部的 Box::into_raw 产生，生命周期不超过本函数作用域，
/// 且未与任何其他引用共存，因此解引用安全。
unsafe { ... }
```

> **审核怎么查**：`grep -rn "unsafe" src/` 应为 0；非 0 时逐条核上面四条。

---

### 5.1 ★ 可见性最小化（Rust 特有的高发问题）

**Rust 的 `pub` 是「全 crate 可见」，而且写起来最省事——所以最容易随手全加。** 后果是编译器**再也发现不了死代码**（`dead_code` lint 失效），重构没有任何约束。

**默认不写 `pub`。** 按下列顺序逐级放宽，**能用小的就不用大的**：

| 可见性 | 用在哪 |
|---|---|
| `fn` / `struct`（无修饰） | **默认**。只在本模块用 |
| `pub(super)` | 只给父模块用（**同一层内部共享**最常见） |
| `pub(crate)` | 跨层但不出 crate |
| `pub` | **只有真正对外暴露的才用**（handler 入口、`AppState`、`AppError`） |

```rust
// ❌ AI 的默认写法：全 pub，dead_code 从此失效
pub fn normalize_title(s: &str) -> String { ... }
pub struct ItemRow { pub id: u64, pub title: String }

// ✅ 最小可见性
fn normalize_title(s: &str) -> String { ... }      // 本模块私有
pub(super) struct ItemRow { id: u64, title: String } // service 同级可见
pub struct ItemResponse { ... }                      // 真正对外
```

**同一条在数据上**：结构体字段也不要全部 `pub`，除非它就是 DTO。
**禁止模块级可变全局**（`static mut` / `lazy_static` 装可变状态）。需要共享用 `AppState` 注入。

> **审核怎么查**：`grep -rn "^pub fn\|^pub struct" src/` 后逐条问「谁在用」。

---

### 5.2 ★ 复用与抽象：默认不抽

**「有重复就抽离」是错的判据。** 正确的判据是**三条件同时满足**：

| # | 条件 | 反例（不该抽） |
|---|---|---|
| 1 | **第三次出现**（Rule of Three） | 只有两处 → 先留着，可能只是巧合 |
| 2 | **变化方向一致**（将来会一起改） | 价格校验 `x > 0` 与库存校验 `x > 0` 长得一样，但**改的时候各改各的** → 不抽 |
| 3 | **不跨层** | handler 与 service 的校验相似 → **绝不能抽成共用函数**，否则等于让 handler 写业务逻辑，破坏 §2 铁律 |

**抽完还要过一关**：如果需要 **5 个布尔参数** 来控制行为，说明它们根本不是同一件事 → **拆回去**。

```rust
// ❌ 过度抽象：参数爆炸说明装错了
fn process(data: &Data, validate: bool, trim: bool, log: bool, strict: bool) { ... }

// ✅ 分开
fn validate(data: &Data) -> Result<()> { ... }
fn normalize(data: &mut Data) { ... }
```

**该抽的典型场景**：
- 同样的 SQL WHERE 条件出现三处（将来一定一起改）
- 多个 handler 都有同样的参数解析（抽成 extractor）
- 多个接口返回同样的错误映射

**不该抽的典型场景**：
- 只是执行顺序相同，业务含义不同
- 跨层复用（违反分层）
- 为了「看起来整洁」而拆成一堆只有一行的函数

---

### 5.3 ★ 社区惯例及其裁决

| 场景 | 遵循 |
|---|---|
| 代码格式 | **`rustfmt` 默认配置，不写 `rustfmt.toml`**（自定义 = 与社区对着干） |
| 命名 | **RFC 430**：函数/变量 `snake_case`、类型 `CamelCase`、常量 `SCREAMING_SNAKE_CASE` |
| HTTP 语义 | **RFC 9110**：`GET` 无副作用、`PUT` 幂等、`POST` 非幂等、`DELETE` 幂等 |
| 时间格式 | **RFC 3339 / ISO 8601**（如 `2026-12-02T22:41:00+08:00`） |
| 错误响应 | 本仓约定 `{"error","message"}`（`plan_server.md` §8.1） |
| 迁移命名 | `{时间戳}_{描述}.sql`，由 `sqlx migrate add` 生成 |

**冲突裁决（必须遵守）**：

> 社区惯例 vs 本仓约定冲突时 → **本仓约定优先**，但**必须在本文档「§11 偏离记录」写清：偏离了哪一条、为什么、谁批准的。**
> 不写记录的偏离，审核按「违反规范」处理。

**理由**：不记录的偏离，下一个人会以为是写错了，然后「顺手改回社区惯例」——那才是真正的漂移。

---

### 5.4 ★ P0 安全与正确性（这七条不满足不得交付）

### ① 输入校验（在 handler 入口）

```rust
// ✅ 校验在进入 service 之前
pub struct CreateItemRequest {
    #[serde(rename_all = "camelCase")]
    pub title: String,          // 1–200 字符，trim 后非空
    pub content: Option<String>, // 缺失 = None；显式 null 也 = None（如业务需要区分，用 Option<Option<T>> 并注释）
}
```

| 要求 | 说明 |
|---|---|
| 长度 / 范围 / 格式 | 全部校验，不信任前端 |
| **区分「缺字段」与「显式 null」** | 用 `Option<T>`；若业务上二者不同，改 `Option<Option<T>>` 并注释说明 |
| 校验位置 | **handler 入口**，service 收到的是已校验数据 |
| 失败 | 返回 `AppError::BadRequest`，**不回传内部详情** |

### ② 分页必须封顶

```rust
pub const MAX_PAGE_SIZE: u32 = 100;      // 上限常量，不是魔数

let limit = query.limit.unwrap_or(20).min(MAX_PAGE_SIZE);  // 静默截断
// 或：if query.limit > MAX_PAGE_SIZE { return Err(AppError::BadRequest(...)) }
```

**必须二选一并保持一致**（本仓建议：**截断**，不给攻击者探测上限的反馈）。
`?limit=999999` 一次拖死数据库，是真实事故的常见来源。

### ③ 禁止 N+1

```rust
// ❌ 循环里查库
for id in ids { repo.find_by_id(id).await?; }

// ✅ 一次查完
repo.find_by_ids(&ids).await?;      // 内部用 WHERE id IN (...)
```

**列表 / 详情接口审核时必查**：是否存在循环内的 SQL 调用。

### ④ 越权校验（认证 ≠ 授权）

本项目「登录即全权限」，但**资源归属仍必须校验**：

```rust
let item = repo.find_by_id(id).await?;
if item.owner_sub != auth.sub {
    return Err(AppError::NotFound);   // ★ 用 404 不用 403，避免泄露「该资源存在」
}
```

**每个按 id 操作的接口都要有这一句。**

### ⑤ 事务边界在 service

```rust
// service 层持有事务，repository 收 &mut Transaction 或 &Pool
let mut tx = pool.begin().await?;
repo.insert(&mut tx, &a).await?;
repo.update(&mut tx, &b).await?;
tx.commit().await?;
```

| 规则 | 说明 |
|---|---|
| 事务在 **service** 开 | repository 不自己 `begin()` |
| 跨表 / 多次写**必须**事务 | 半成功的数据比失败更难查 |
| 只读单查不加事务 | 避免无谓开销 |

### ⑥ SQL 只能参数绑定

```rust
// ❌ 拼接 → SQL 注入
let sql = format!("SELECT * FROM items WHERE id = {}", id);

// ✅ 绑定
sqlx::query_as::<_, ItemRow>("SELECT id, title FROM items WHERE id = ?").bind(id)
```

**动态排序 / 列名无法绑定，必须白名单**：

```rust
const SORTABLE: &[&str] = &["created_at", "title"];
if !SORTABLE.contains(&sort.as_str()) { return Err(AppError::BadRequest(...)); }
```

### ⑦ 错误处理与日志：只在最外层记一次

| 层 | 做什么 |
|---|---|
| repository | 只 `?` 上抛，**不打日志** |
| service | 用 `.context("...")` 补业务语义，**不打日志** |
| handler / 中间件 | **在这里记录一次**（含 trace id），转成 `AppError` |

```rust
// ❌ 每层都 log → 同一个错误打三条
log::error!("query failed: {e}");

// ✅ 内层补语义，最外层记一次
repo.find_by_id(id).await.context("加载 item 失败")?;
```

**错误类型分工**：
- `thiserror` → **对外**（`AppError`，可映射 HTTP 状态码）
- `anyhow` → **内部**（带 context 的链路）；进 `AppError::Internal` 时**不把 detail 返给客户端**

---

### 5.5 ★ 唯一出口（后端两条）

> **目的**：将来要加响应头、改时间格式、统一包一层 `{data: ...}`、加 SQL 日志/超时/慢查询检测 —— **只改一处**，不用改几十个 handler。

#### ① 响应唯一出口：`src/response.rs`

**所有 handler 的成功返回都必须经 `ApiResponse<T>`**，不允许直接 `Json<T>`。

```rust
// src/response.rs —— 全后端唯一的成功响应出口
pub enum ApiResponse<T> {
    Ok(T),          // 200
    Created(T),     // 201
    NoContent,      // 204
}

impl<T: Serialize> IntoResponse for ApiResponse<T> {
    fn into_response(self) -> Response {
        match self {
            Self::Ok(v)       => (StatusCode::OK, Json(v)).into_response(),
            Self::Created(v)  => (StatusCode::CREATED, Json(v)).into_response(),
            Self::NoContent   => StatusCode::NO_CONTENT.into_response(),
        }
    }
}
```

**handler 签名统一**：

```rust
// ✅ 所有 handler 都是这个形状
async fn list_items(/* ... */) -> Result<ApiResponse<ItemListResponse>, AppError>
```

| 禁止 | 原因 |
|---|---|
| ❌ `-> Result<Json<T>, AppError>` | 绕过唯一出口，将来加统一包装要改所有 handler |
| ❌ 直接构造 `(StatusCode, Json)` | 同上 |
| ❌ 在 handler 里手拼响应体 | 同上 |

> **`AppError` 是失败出口，`ApiResponse` 是成功出口——两者合起来才是完整的「唯一出口」。**

#### ② SQL 唯一出口：`src/repository/mod.rs`

因为选了 `query_as`（**SQL 无编译期保护**），所有 SQL 必须经统一函数执行，否则将来加日志 / 超时 / 慢查询检测要改几十处。

```rust
// src/repository/mod.rs —— 全后端唯一的 SQL 执行入口
pub(crate) async fn query_one<T>(pool: &Pool, sql: &str, args: Args<'_>) -> Result<T, AppError>
where T: for<'r> FromRow<'r, MySqlRow> { /* 统一：超时、错误映射、可选日志 */ }

pub(crate) async fn query_many<T>(pool: &Pool, sql: &str, args: Args<'_>) -> Result<Vec<T>, AppError>
where T: for<'r> FromRow<'r, MySqlRow> { /* 同上 */ }
```

| 规则 | 说明 |
|---|---|
| repository 内**只用**这两个函数 | 禁止直接 `sqlx::query_as(...).fetch_one(pool)` |
| 事务版本 | 加 `query_one_tx` / `query_many_tx`（收 `&mut Transaction`） |
| 好处 | 加 SQL 耗时日志、查慢查询、统一超时 —— **都只改这两个函数** |

```rust
// ❌ 绕过入口
sqlx::query_as::<_, ItemRow>("SELECT ...").bind(id).fetch_one(pool).await?;

// ✅ 走唯一出口
query_one::<ItemRow>(pool, "SELECT ...", args!(id)).await?;
```

> **审核怎么查**：`grep -rn "sqlx::query" src/repository/ | grep -v "repository/mod.rs"` 应为 0。

---


## 6. 注释规范

| 规则 | 说明 |
|---|---|
| **语言** | **中文** |
| **写什么** | 写**为什么**，不写**做什么**（代码已经表达「做什么」） |
| **公开项** | `pub fn` / `pub struct` 用 `///` 文档注释，说清语义与副作用 |
| **复杂 SQL** | 在 repository 函数上方用 `///` 说明查询意图与索引假设 |
| **安全性** | 涉及认证、注入、越权的地方**必须有注释**说明防护点 |
| **★ 结构体字段** | **每个字段必须有中文注释**，见 §6.1 |

### 6.1 ★ 结构体 / 枚举的字段必须有中文注释

**为什么这条重要**：本项目用 `query_as`（**运行时校验**），字段错位**不会编译报错**。而 `ItemRow` 有 8 个字段时，光看名字根本不知道 `status: i8` 里 0/1/2 分别是什么——这是 debug 时最致命的。

**规则**：

| 对象 | 要求 |
|---|---|
| 结构体的**每个字段** | `///` 中文注释，说明**含义**与**单位 / 格式**（如「毫秒」「UTC」「字符数」） |
| **枚举 / 状态码字段** | **必须写出每个值的含义** ← 最容易漏、最致命 |
| 枚举类型本身 | 每个变体都要注释 |
| 可空字段 | 说明「什么情况下为 `None`」 |

```rust
/// 物品表的一行（与 `items` 表列名一一对应）
pub(super) struct ItemRow {
    /// 主键
    pub id: u64,
    /// 标题，1–200 字符
    pub title: String,
    /// 状态：0=草稿 1=已发布 2=已归档
    pub status: i8,
    /// 创建时间（UTC）
    pub created_at: OffsetDateTime,
    /// 删除时间；未删除时为 None
    pub deleted_at: Option<OffsetDateTime>,
}

/// 发布状态
pub(super) enum ItemStatus {
    /// 草稿，仅创建者可见
    Draft,
    /// 已发布，所有人可见
    Published,
    /// 已归档，只读
    Archived,
}
```

**★ 状态码必须写在注释里**，因为 AI 写代码时最容易把 `status == 1` 猜成「已发布」（其实可能是别的）。

### 6.2 ★ 禁止魔法数字

```rust
// ❌ 读代码的人不知道 1 是什么
if item.status == 1 { ... }

// ✅ 用枚举
if item.status == ItemStatus::Published as i8 { ... }

// ✅ 或至少用常量
const STATUS_PUBLISHED: i8 = 1;
if item.status == STATUS_PUBLISHED { ... }
```

同理：错误码字符串也**集中定义**（`const ERR_UNAUTHORIZED: &str = "unauthorized"`），不在各处硬写。

### 6.3 ★ 时间一律 UTC 存储

数据库与后端内部**全部用 UTC**（`OffsetDateTime` 的 offset 为 0），**只有前端展示时**才转本地时区。

理由：混用本地时区会导致「同一时刻不同表示」「夏令时重复/缺失」等难以复现的 bug。

```rust
/// 按 kid 精确匹配公钥验签。
///
/// 为什么不放宽到「找不到就用默认 key」：那等于允许用任何已知公钥通过验签，
/// 攻击者可自签 token 混入。见 plan_server.md §7.5 易错点①。
async fn verify_by_kid(...) -> Result<AuthContext, AppError> { ... }
```

---

## 7. 提交与 PR

### 7.1 提交信息格式（★ 首行必须带需求编号）

```
<需求编号>: <动词> <对象>

[可选正文：为什么这么做、影响面]
```

例：

```
20261202-auth: 实现 JWT 验签中间件
20261202-auth: 修复过期 token 未返回 401
20261202-auth: 新增 items 表迁移
```

**正文必须写清**：
- 依赖变更：`包名@版本 + 理由`
- 破坏性变更：说明影响面

### 7.2 PR 描述必填

| 项 | 要求 |
|---|---|
| 变更目的 | 需求编号 + 一句话 |
| 变更内容 | 实质描述，**禁止**「fix bug」「优化代码」 |
| 审核结论 | 按 `plan_team.md` §6.4 格式整段粘贴 |
| 测试证据 | `dev` 分支**当前** CI 绿链接（不是历史某次） |
| 影响面 | 是否改迁移 / 是否改接口 / 是否影响移动端 |

---

## 8. 质量闸门

### 8.1 本地闸门（交付测试前必须自己过）

```bash
export CARGO_BUILD_JOBS=1        # ★ 2 核 3GB 无 swap，防 OOM

cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo check --all-targets        # ★ 不能省 --all-targets
```

**证据**：三条命令的**完整输出**写进开发文档阶段二。

**同一时刻只允许一个 agent 跑 cargo**——出现 `Blocking waiting for file lock` 就停下，不要重试。

### 8.2 CI（唯一权威验证层）

本机没有 MySQL / Docker，`verify` job 才是 SQL 正确性的唯一证明。

### 8.3 DoD（Definition of Done）

一个后端任务完成 = **全部满足**：

1. 分层铁律无违反
2. Response/Request DTO 都加了 `#[serde(rename_all = "camelCase")]`
3. 新增/改动的**每个 repository 函数**都有集成测试，且**真实写入 + 读回**
4. 本地闸门三条全过（证据在开发文档阶段二）
5. `contract/openapi.yaml` 与冻结稿逐字一致
6. 无敏感值进日志；错误不把 `sqlx::Error` 详情返给客户端
7. 文件结构有变更 → aoci 索引已刷新且同提交
8. `dev` 的 CI 绿

---

## 9. 禁止事项汇总

1. ❌ 直接推 `main`（只能 `dev` → PR）
2. ❌ 修改 `.github/**`（归人；需要改只提变更请求）
3. ❌ 提交任何密钥 / token / 私钥 / 真实 `DATABASE_URL`
4. ❌ 修改已合入 `dev` 的迁移文件（只能追加）
5. ❌ 在 `person_web` 或其他路径下写后端代码
6. ❌ 简化认证七步契约（**尤其不得省略 `role` 检查**）
7. ❌ 建 `.sqlx/` 目录或手写它
8. ❌ 本地 `.env` 写 `DATABASE_URL`
9. ❌ 写其他角色的产物（`tests/**` 归测试，见 skill 写域表）
10. ❌ 依赖变更不与 `Cargo.toml` 同提交

---

## 10. 遇到不确定时

| 情况 | 动作 |
|---|---|
| 需求/验收标准不清 | **退回编排者**，不自行猜测补全 |
| 契约未冻结或缺失 | 退回，等 N5 |
| 技术方案有两种合理解法 | 写进开发文档的「风险 / 待确认点」，交审核 A |
| 规范之间冲突 | 按本文件开头的优先级处理；仍冲突 → 退回编排者 |

### 10.1 ★ 编码层的岔路口（这些**必须问**，不要自己拍板）

AI 遇到这类选择时会按「看起来更专业」拍板，但正确判据是「更适合这个项目」。**以下六种必须退回**：

| 岔路 | 为什么不能自己定 |
|---|---|
| **这段该抽成函数 / 模块吗？** | 抽错比重复贵得多（§5.2） |
| **该加一个新依赖吗？** | 包体积 / 维护活跃度 / 许可证 / 与锁定版本冲突 |
| **这条社区惯例要不要偏离？** | 偏离必须记录（§5.3），不能默默做 |
| **这个 `pub` 真的需要吗？** | 不确定 → 先用小的，编译不过再说 |
| **要不要加索引 / 改表结构？** | 属策划阶段决策（`plan_server.md` §14.4），不是开发临时决定 |
| **这条规范与需求冲突怎么办？** | 可能需求本身要调整，交 leader |

**注意**：这不是「什么都要问」。**能通过读本文档、读 `plan_server.md`、读验收标准得到答案的，必须自己解决**——只在「文档没写、且影响面超出本次改动」时才问。

---

## 11. 偏离记录（★ 本仓对社区惯例的显式例外）

> 每一条都要写清「偏离了什么、为什么、谁批准」。**不写记录的偏离按违规处理。**

| # | 偏离的惯例 | 本仓做法 | 原因 | 批准 |
|---|---|---|---|---|
| 1 | 默认不建 `.sqlx/` 离线缓存 | 用 `query_as` 运行时校验 | 本机无 MySQL，`.sqlx` 会把本地闸门堵死（`plan_server.md` §4.3） | 已定稿 |
| 2 | 不用 `chrono`，用 `time` | 全库 `OffsetDateTime` | 与 `chrono` 类型系统冲突，二者只能开一个 | 已定稿 |
| 3 | 不启用 `sub` 白名单 | 靠 Supabase 关闭开放注册 | 避免重复名单（`plan_server.md` §7.2） | 已定稿 |
| 4 | 认证失败一律 401 | 不区分「缺 token / 过期 / 角色不对」 | 403 会泄露「token 本身合法」 | 已定稿 |

**新增偏离时**：在开发文档「风险 / 待确认点」提出 → 审核 A 判定 → 批准后补进本表。

---

## 12. ★ P1：AI 通病（会显著降质，但不是硬阻断）

> 本节条目**不列入必读一屏**，遇到对应场景时查阅。审核按「非阻断问题」记录。

### 12.1 依赖引入门槛（★ 最容易被滥用的一条）

AI 的倾向是「遇到一个函数就引一个包」。**引入前必须依次回答五个问题，任一不过就别加**：

| # | 问题 | 不过则 |
|---|---|---|
| 1 | **标准库 / 现有依赖能不能做到？** | 能就不要加（例：`uuid` vs `std` 自造、`serde_json` 已够） |
| 2 | 这个包**还在维护吗**？最近提交 / 发版在 1 年内？ | 停更包一律不加 |
| 3 | **许可证兼容吗**？ | MIT / Apache-2.0 可；GPL 需人确认 |
| 4 | **依赖树有多深**？会不会引入重编译链（如需要 cmake/nasm） | 本机 musl 编译是硬约束（`plan_server.md` §2.2） |
| 5 | 只为了**一个函数 / 一行代码**？ | 那不如自己写 |

**流程**：新依赖必须在开发文档「依赖变更声明」写清 `包名@版本 + 理由 + 上面 5 问的结论`，**经审核 A 通过**。

```toml
# ❌ 为一个字符串工具引一个大包
heck = "0.5"            # 只为了 to_snake_case 一行

# ✅ 自己写 3 行，或用已引入的依赖
```

> **反例提醒**：`aws_lc_rs` 被避开就是因为它的编译链要 cmake/nasm（`plan_server.md` §2.2 ①）——**依赖的构建成本也是成本**。

### 12.2 日志：级别、内容与防重复

**已经在 §5.4 ⑦ 定了「只在最外层记一次」。这里补具体写法。**

| 级别 | 用在哪 |
|---|---|
| `error` | 需要人介入：数据库连不上、迁移失败、配置缺失 |
| `warn` | 可自愈但异常：重试成功、降级生效、非法但已拒绝的请求 |
| `info` | 生命周期：启动、迁移完成、关机 |
| `debug` | 请求细节、SQL 参数 |

#### 脱敏范围（★ 个人项目的明确取舍）

**本项目是个人项目，数据都是自己的，因此业务数据的脱敏要求放宽**：

| 内容 | 要求 |
|---|---|
| SQL 参数（如 `WHERE id = 42`） | ✅ **可以打**，不必脱敏 |
| 请求体 / 响应体细节 | ✅ **可以打**（debug 级） |
| 用户业务字段 | ✅ 可以打 |
| **密码 / token / 私钥 / 公钥集 / 完整 `DATABASE_URL`** | ❌ **永远禁止** |

**为什么后一类不能放宽**：这不是「隐私」问题，是**凭据泄露**问题。日志内容可能被 AI 当作示例写进文档、测试 fixture 或提交信息；一旦那条内容里含真实密码，就是生产库失守。**这也和硬规则「公开仓库不得提交密钥」是同一条防线的延伸。**

```rust
// ❌ 把连接串（含密码）打出来
tracing::info!("connecting to {}", database_url);

// ✅ 只打 host/port
tracing::info!(host = %host_of(&database_url), port = port_of(&database_url), "connecting");

// ✅ SQL 参数可以打（个人项目）
tracing::debug!(id = id, "querying item by id");
```

**每条日志带 trace id**；**禁止在循环里打 info 级日志**（会刷爆）。

### 12.3 死代码与 `#[allow]`

| 禁止 | 说明 |
|---|---|
| ❌ `#[allow(dead_code)]` 掩盖问题 | 不用就删；**确实预留的**必须 `// TODO(<编号>): 说明为什么留着` |
| ❌ `#[allow(clippy::...)]` 随手放行 | 必须写明理由；CI 是 `-D warnings`，放行等于绕过闸门 |
| ❌ 注释掉的代码块 | 直接删，git 里有历史 |
| ❌ `_unused` 前缀续命 | 同上，直接删 |

```rust
// ❌
#[allow(dead_code)]
fn old_helper() { ... }

// ✅ 要么删，要么说明
// TODO(20261202-migr): 迁移期保留，下个需求删除
fn old_helper() { ... }
```

### 12.4 错误 context 链路

**每一层上抛时补一句「当时在做什么」**，否则最终日志只有 `database error`，无法定位。

```rust
// ❌ 信息在传播中丢失
repo.find_by_id(id).await?;

// ✅ 逐层补语义
repo.find_by_id(id).await
    .context("查询 item 失败")?;          // service 层
// handler 层再包一层
.context(format!("GET /api/items/{id}"))?;
```

**规则**：`context` 写**动作 + 关键参数**，不写「出错了」这类无信息的话。

---

## 13. ★ P2：社区惯例的细节（按需查阅）

### 13.1 迁移的向后兼容（★ 只写「只能追加」是不够的）

`plan_server.md` 硬规则 7 说「已合入 `dev` 的迁移不得修改，只能追加」。**但追加也可能让线上挂掉**：

| 危险操作 | 后果 | 正确做法 |
|---|---|---|
| `DROP COLUMN` | 旧代码还在读它 → 500 | **两步走**：先发「代码不再读该列」的版本，下个需求再删列 |
| `RENAME COLUMN` | 同上 | 新增列 + 双写 + 迁移数据 + 删旧列（三次发布） |
| 加 `NOT NULL` 无默认值 | 已有行插入失败 | 先加可空 → 回填 → 再加约束 |
| 改列类型（如 `INT`→`BIGINT`） | 锁表 / 溢出 | 评估数据量；大表要走在线变更 |
| 加唯一索引（有重复数据） | 迁移失败 → **进程退出**（`plan_server.md` §5.1） | 先清洗数据 |

**判断标准**：**这次迁移执行时，线上跑的是上一版代码。它还能正常工作吗？**

写迁移时在开发文档「变更范围」里注明属于哪一类（安全 / 需两步 / 需三步）。

### 13.2 索引意识

本项目用 `query_as` 手写 SQL，**没有 ORM 帮你提醒**。

| 要求 | 说明 |
|---|---|
| 新表的**查询条件字段**要考虑索引 | 尤其 `WHERE` / `JOIN ON` / `ORDER BY` 涉及的列 |
| 高频查询的**排序字段**要考虑联合索引 | 顺序要匹配 `ORDER BY` |
| 开发文档里写一句 | 「本需求的查询走 XXX 索引」或「数据量小，暂不建索引」 |
| 不要在低基数列建单列索引 | 如 `is_active`（只有两个值），选择性太低 |

**不要过度建索引**：每个索引都会拖慢写入。**有明确查询场景才建。**

### 13.3 输入与序列化细节

| 项 | 规则 |
|---|---|
| 数值精度 | 金额 / 比例**不用 `f64`**（二进制浮点误差）；用整数分或 `Decimal` |
| 字符串长度 | 校验字符数还是字节数要明确（中文按字节算差异大） |
| 枚举 | 对外用字符串，**不用数字下标**（加成员会错位） |
| 空集合 vs null | 列表接口返回 `[]` 不返回 `null`（前端少一处判空） |
| 大整数 | `u64` 转 JSON 可能超出 JS 安全整数范围（2^53），必要时转字符串 |
