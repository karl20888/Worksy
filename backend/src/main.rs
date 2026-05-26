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
use tower_http::{
    cors::CorsLayer,
    services::{ServeDir, ServeFile},
    trace::TraceLayer,
};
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
        // global search
        .route("/search", get(handlers::search::search))
        // audit logs
        .route("/audit-logs", get(handlers::audit::list_audit_logs))
        // admin: outbound emails
        .route(
            "/admin/outbound-emails",
            get(handlers::admin::list_outbound_emails),
        )
        .route(
            "/admin/outbound-emails/summary",
            get(handlers::admin::outbound_email_summary),
        )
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
        .route(
            "/iterations/:id/start",
            post(handlers::iterations::start_iteration),
        )
        .route(
            "/iterations/:id/close",
            post(handlers::iterations::close_iteration),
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
        // bug state machine
        .route(
            "/work-items/:id/bug/transition",
            post(handlers::bugs::bug_transition),
        )
        .route(
            "/work-items/:id/bug-extras",
            get(handlers::bugs::get_bug_extras),
        )
        // work item links
        .route(
            "/work-items/:id/links",
            get(handlers::work_item_links::list_links)
                .post(handlers::work_item_links::add_link),
        )
        .route(
            "/work-item-links/:link_id",
            axum::routing::delete(handlers::work_item_links::delete_link),
        )
        // requirements
        .route(
            "/projects/:id/requirements",
            get(handlers::requirements::list_requirements)
                .post(handlers::requirements::create_requirement),
        )
        .route(
            "/requirements/:id",
            get(handlers::requirements::get_requirement)
                .patch(handlers::requirements::update_requirement)
                .delete(handlers::requirements::delete_requirement),
        )
        .route(
            "/requirements/:id/submit",
            post(handlers::requirements::submit_requirement),
        )
        .route(
            "/requirements/:id/approve",
            post(handlers::requirements::approve_requirement),
        )
        .route(
            "/requirements/:id/reject",
            post(handlers::requirements::reject_requirement),
        )
        .route(
            "/requirements/:id/archive",
            post(handlers::requirements::archive_requirement),
        )
        .route(
            "/requirements/:id/reopen",
            post(handlers::requirements::reopen_requirement),
        )
        .route(
            "/requirements/:id/reviews",
            get(handlers::requirements::list_reviews),
        )
        .route(
            "/requirements/:id/links",
            get(handlers::requirements::list_requirement_links)
                .post(handlers::requirements::add_requirement_link),
        )
        .route(
            "/requirements/:req_id/links/:wi_id",
            axum::routing::delete(handlers::requirements::remove_requirement_link),
        )
        .route(
            "/work-items/:id/requirements",
            get(handlers::requirements::list_work_item_requirements),
        )
        // test cases
        .route(
            "/projects/:id/test-cases",
            get(handlers::test_cases::list_test_cases)
                .post(handlers::test_cases::create_test_case),
        )
        .route(
            "/test-cases/:id",
            get(handlers::test_cases::get_test_case)
                .patch(handlers::test_cases::update_test_case)
                .delete(handlers::test_cases::delete_test_case),
        )
        .route(
            "/test-cases/:id/archive",
            post(handlers::test_cases::archive_test_case),
        )
        .route(
            "/test-cases/:id/reactivate",
            post(handlers::test_cases::reactivate_test_case),
        )
        .route(
            "/test-cases/:id/links",
            get(handlers::test_cases::list_test_case_links)
                .post(handlers::test_cases::add_test_case_link),
        )
        .route(
            "/test-cases/:tc_id/links/:wi_id",
            axum::routing::delete(handlers::test_cases::remove_test_case_link),
        )
        .route(
            "/work-items/:id/test-cases",
            get(handlers::test_cases::list_work_item_test_cases),
        )
        // test runs
        .route(
            "/test-cases/:id/runs",
            get(handlers::test_runs::list_test_case_runs)
                .post(handlers::test_runs::create_test_run),
        )
        .route(
            "/projects/:id/test-runs",
            get(handlers::test_runs::list_project_test_runs),
        )
        .route(
            "/test-runs/:id",
            patch(handlers::test_runs::update_test_run),
        )
        .route(
            "/test-runs/:id/create-bug",
            post(handlers::test_runs::create_bug_from_run),
        )
        // drawings
        .route(
            "/projects/:id/drawings",
            get(handlers::drawings::list_drawings).post(handlers::drawings::create_drawing),
        )
        .route(
            "/drawings/:id",
            get(handlers::drawings::get_drawing)
                .patch(handlers::drawings::update_drawing)
                .delete(handlers::drawings::delete_drawing),
        )
        .route(
            "/drawings/:id/snapshot",
            post(handlers::drawings::snapshot_drawing),
        )
        .route(
            "/drawings/:id/revisions",
            get(handlers::drawings::list_revisions),
        )
        .route(
            "/drawing-revisions/:id",
            get(handlers::drawings::get_revision),
        )
        .route(
            "/drawings/:id/links",
            get(handlers::drawings::list_drawing_links)
                .post(handlers::drawings::add_drawing_link),
        )
        .route(
            "/drawings/:drw_id/links/:target_type/:target_id",
            axum::routing::delete(handlers::drawings::remove_drawing_link),
        )
        .route(
            "/requirements/:id/drawings",
            get(handlers::drawings::list_requirement_drawings),
        )
        .route(
            "/work-items/:id/drawings",
            get(handlers::drawings::list_work_item_drawings),
        )
        .route(
            "/wiki-pages/:id/drawings",
            get(handlers::drawings::list_wiki_page_drawings),
        )
        .route(
            "/drawings/:id/thumbnail",
            post(handlers::drawings::upload_thumbnail).get(handlers::drawings::get_thumbnail),
        )
        // project wiki
        .route(
            "/projects/:id/wiki/pages",
            get(handlers::wiki::list_wiki_pages),
        )
        .route(
            "/projects/:id/wiki/pages/:slug",
            patch(handlers::wiki::update_wiki_page),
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
        // comments
        .route(
            "/comments",
            get(handlers::comments::list_comments).post(handlers::comments::create_comment),
        )
        .route(
            "/comments/:id",
            patch(handlers::comments::update_comment)
                .delete(handlers::comments::delete_comment),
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
        // inline image uploads (Markdown 编辑器 / 文档)
        .route(
            "/uploads/image",
            post(handlers::uploads::upload_inline_image),
        )
        .route(
            "/uploads/inline/*path",
            get(handlers::uploads::serve_inline_image),
        )
        // 附件流式预览(供 <img>/<embed>/<video>/<audio> 内联渲染)
        .route(
            "/uploads/preview/:attachment_id",
            get(handlers::uploads::preview_attachment),
        )
        // dashboard
        .route("/dashboard/overview", get(handlers::dashboard::overview))
        .route("/dashboard/gantt", get(handlers::dashboard::gantt))
        .route("/dashboard/burndown", get(handlers::dashboard::burndown))
        .route("/dashboard/bug-trend", get(handlers::dashboard::bug_trend))
        .route("/dashboard/velocity", get(handlers::dashboard::velocity))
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

    let mut app = Router::new()
        .nest("/api", api)
        .layer(CorsLayer::permissive())
        .layer(TraceLayer::new_for_http());

    // iter/3：若设置了 EXCALIDRAW_STATIC_DIR，把 Excalidraw 子项目 dist 挂到 /excalidraw 子路径
    // 必须放在主 admin fallback 之前，否则被通配 fallback 抢走
    if let Ok(exc_dir) = std::env::var("EXCALIDRAW_STATIC_DIR") {
        app = app.nest_service("/excalidraw", ServeDir::new(&exc_dir));
        tracing::info!("serving excalidraw from {}", exc_dir);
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
