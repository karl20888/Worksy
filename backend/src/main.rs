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

    let db = db::connect(&config.database_url).await?;
    bootstrap::ensure_schema(&db).await?;
    bootstrap::seed_initial(&db).await?;
    bootstrap::ensure_upload_dir(&config.upload_dir)?;

    let notifier = Arc::new(NotifyDispatcher::new());
    let config_arc = Arc::new(config.clone());

    // 启动后台 mailer worker
    let _mailer_handle = workers::mailer::spawn(db.clone(), config_arc.clone());

    let state = state::AppState::new(db, config.clone(), notifier);
    let mut app = worksy_backend::build_app(state);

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
