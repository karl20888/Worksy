mod auth;
mod bootstrap;
mod config;
mod db;
mod entity;
mod error;
mod handlers;
mod services;
mod state;
mod utils;
mod workers;

use std::{net::SocketAddr, sync::Arc};

use axum::{
    extract::DefaultBodyLimit,
    routing::{get, patch, post},
    Router,
};
use tower_http::{cors::CorsLayer, trace::TraceLayer};
use tracing_subscriber::{fmt, EnvFilter};

use crate::services::notify::NotifyDispatcher;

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
    tracing::info!(
        "worksy backend booting on {}:{}",
        config.host,
        config.port
    );

    let db = db::connect(&config.database_url).await?;
    bootstrap::ensure_schema(&db).await?;
    bootstrap::seed_initial(&db).await?;
    bootstrap::ensure_upload_dir(&config.upload_dir)?;

    let upload_limit = config.max_upload_bytes + 1024 * 1024;
    let notifier = Arc::new(NotifyDispatcher::new());
    let config_arc = Arc::new(config.clone());

    // 启动后台 mailer worker
    let _mailer_handle = workers::mailer::spawn(db.clone(), config_arc.clone());

    let state = state::AppState::new(db, config.clone(), notifier);

    let api = Router::new()
        .route("/health", get(handlers::health::ping))
        .route("/auth/register", post(handlers::auth::register))
        .route("/auth/login", post(handlers::auth::login))
        .route("/auth/me", get(handlers::auth::me))
        .route("/users", get(handlers::members::search_users))
        // projects
        .route(
            "/projects",
            get(handlers::projects::list_projects).post(handlers::projects::create_project),
        )
        .route(
            "/projects/:id",
            get(handlers::projects::get_project)
                .patch(handlers::projects::update_project)
                .delete(handlers::projects::delete_project),
        )
        .route(
            "/projects/:id/members",
            get(handlers::members::list_members).post(handlers::members::add_member),
        )
        .route(
            "/projects/:id/members/:user_id",
            patch(handlers::members::update_member).delete(handlers::members::remove_member),
        )
        // iterations
        .route(
            "/projects/:id/iterations",
            get(handlers::iterations::list_iterations).post(handlers::iterations::create_iteration),
        )
        .route(
            "/iterations/:id",
            get(handlers::iterations::get_iteration)
                .patch(handlers::iterations::update_iteration)
                .delete(handlers::iterations::delete_iteration),
        )
        // work items
        .route(
            "/projects/:id/work-items",
            get(handlers::work_items::list_work_items).post(handlers::work_items::create_work_item),
        )
        .route(
            "/work-items/:id",
            get(handlers::work_items::get_work_item)
                .patch(handlers::work_items::update_work_item)
                .delete(handlers::work_items::delete_work_item),
        )
        // documents
        .route(
            "/projects/:id/documents",
            get(handlers::documents::list_documents).post(handlers::documents::create_document),
        )
        .route(
            "/documents/:id",
            get(handlers::documents::get_document)
                .patch(handlers::documents::update_document)
                .delete(handlers::documents::delete_document),
        )
        .route(
            "/documents/:id/revisions",
            get(handlers::documents::list_revisions),
        )
        .route(
            "/document-revisions/:id",
            get(handlers::documents::get_revision),
        )
        // attachments
        .route(
            "/attachments",
            get(handlers::attachments::list_attachments)
                .post(handlers::attachments::upload_attachment),
        )
        .route(
            "/attachments/:id",
            axum::routing::delete(handlers::attachments::delete_attachment),
        )
        .route(
            "/attachments/:id/download",
            get(handlers::attachments::download_attachment),
        )
        // dashboard
        .route("/dashboard/overview", get(handlers::dashboard::overview))
        .route("/dashboard/gantt", get(handlers::dashboard::gantt))
        .route("/dashboard/burndown", get(handlers::dashboard::burndown))
        .route("/dashboard/bug-trend", get(handlers::dashboard::bug_trend))
        // notifications
        .route(
            "/notifications",
            get(handlers::notifications::list_notifications),
        )
        .route(
            "/notifications/unread-count",
            get(handlers::notifications::unread_count),
        )
        .route(
            "/notifications/read",
            post(handlers::notifications::mark_read),
        )
        .route(
            "/notifications/stream",
            get(handlers::notifications::stream),
        )
        .layer(DefaultBodyLimit::max(upload_limit))
        .with_state(state);

    let app = Router::new()
        .nest("/api", api)
        .layer(CorsLayer::permissive())
        .layer(TraceLayer::new_for_http());

    let addr: SocketAddr = format!("{}:{}", config.host, config.port).parse()?;
    let listener = tokio::net::TcpListener::bind(addr).await?;
    tracing::info!("listening on http://{}", addr);
    axum::serve(listener, app).await?;

    Ok(())
}
