use worksy_backend::{bootstrap, config, db, services::notify::NotifyDispatcher, state, workers};

use std::{net::SocketAddr, sync::Arc};

use tower_http::services::{ServeDir, ServeFile};
use tracing_subscriber::{fmt, EnvFilter};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    dotenvy::dotenv().ok();

    let _ = fmt::Subscriber::builder()
        .with_env_filter(
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| EnvFilter::new("worksy_backend=info,sea_orm=warn,sqlx=warn")),
        )
        .try_init();

    let config = config::Config::from_env()?;
    tracing::info!("worksy backend booting on {}:{}", config.host, config.port);

    // 弱 JWT 密钥检测：release 拒启，debug 大字警告（照顾本地开发）
    if config::jwt_secret_is_weak(&config.jwt_secret) {
        #[cfg(not(debug_assertions))]
        anyhow::bail!(
            "JWT_SECRET 是占位值或太短(<32字节)，生产构建拒绝启动；请换成强随机值（如 openssl rand -hex 32）"
        );
        #[cfg(debug_assertions)]
        tracing::error!("⚠️ JWT_SECRET 仍是占位值或太短(<32字节)——上生产前必须换成强随机值！");
    }

    let db = db::connect(&config.database_url).await?;
    bootstrap::ensure_schema(&db).await?;
    bootstrap::seed_initial(&db).await?;
    bootstrap::seed_default_roles(&db).await?;
    bootstrap::seed_organization_members(&db).await?;
    bootstrap::seed_ai_providers(&db).await?;
    bootstrap::ensure_upload_dir(&config.upload_dir)?;
    // 给所有仓库回填分支保护 pre-receive 钩子（老库平滑升级，幂等）
    match worksy_backend::services::git_protection::ensure_all(&db).await {
        Ok(n) => tracing::info!("分支保护钩子已就绪：{n} 个仓库"),
        Err(e) => tracing::warn!("回填分支保护钩子失败(忽略): {e}"),
    }

    let notifier = Arc::new(NotifyDispatcher::new());
    let config_arc = Arc::new(config.clone());

    // 启动后台 mailer worker
    let _mailer_handle = workers::mailer::spawn(db.clone(), config_arc.clone());

    let state = state::AppState::new(db, config.clone(), notifier);
    let mut app = worksy_backend::build_app(state);

    // 生产单端口部署：画板子应用 dist 挂到 /excalidraw（必须在 admin 的 / fallback 之前注册，
    // 否则 /excalidraw/* 会被 admin 的 SPA fallback 接住、返回 admin 的 index.html → 画板白屏）。
    // dev 模式不设此项：画板走 admin vite 的 /excalidraw 代理到 :5274 子应用 dev server。
    if let Some(exc_dir) = config.excalidraw_static_dir.as_deref() {
        let index_path = std::path::PathBuf::from(exc_dir).join("index.html");
        let serve_dir = ServeDir::new(exc_dir).fallback(ServeFile::new(index_path));
        app = app.nest_service("/excalidraw", serve_dir);
        tracing::info!("serving excalidraw sub-app from {}", exc_dir);
    }

    // 设计子应用（OpenPencil）：dist 挂到 /openpencil。dev+prod 统一由 backend 托管
    // （A 是 vendored 第三方静态站、无需热更新）。
    // 注意：**不加 SPA fallback**——OpenPencil 是 iframe 子应用、只从 /openpencil/ 根加载，无深链接。
    // 关键：缺失的静态资源（如某些 wasm）必须返回 404，绝不能 fallback 成 index.html(HTML)，
    // 否则浏览器把 HTML 当 wasm 解析、报 "magic word" 错误，掩盖真实的资源缺失。
    // ServeDir 默认 append_index_html_on_directories=true，故 /openpencil/ 仍返回 index.html。
    if let Some(op_dir) = config.openpencil_static_dir.as_deref() {
        // Cache-Control: no-cache —— index.html 走 vite hash 文件名，重建/升级后 hash 变、旧文件被删；
        // 若浏览器缓存旧 index.html（默认仅 Last-Modified → 启发式缓存）会请求已删除的旧 hash 资源 404、
        // 编辑器白屏。no-cache 强制每次带 If-Modified-Since 回源校验（未变返 304，开销极小），根治陈旧 bundle。
        let op_svc = tower::ServiceBuilder::new()
            .layer(tower_http::set_header::SetResponseHeaderLayer::overriding(
                axum::http::header::CACHE_CONTROL,
                axum::http::HeaderValue::from_static("no-cache"),
            ))
            .service(ServeDir::new(op_dir));
        app = app.nest_service("/openpencil", op_svc);
        tracing::info!(
            "serving openpencil sub-app from {} (no SPA fallback, no-cache)",
            op_dir
        );
    }

    // 生产单端口部署：若设置了 STATIC_DIR，把前端 dist 挂到 /，SPA 路由 fallback 到 index.html
    if let Some(static_dir) = config.static_dir.as_deref() {
        let index_path = std::path::PathBuf::from(static_dir).join("index.html");
        let serve_dir = ServeDir::new(static_dir).fallback(ServeFile::new(index_path));
        app = app.fallback_service(serve_dir);
        tracing::info!("serving static frontend from {}", static_dir);
    }

    let addr: SocketAddr = format!("{}:{}", config.host, config.port).parse()?;
    let listener = tokio::net::TcpListener::bind(addr).await?;
    tracing::info!("listening on http://{}", addr);
    axum::serve(listener, app).await?;

    Ok(())
}
