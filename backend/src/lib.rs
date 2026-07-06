//! Worksy backend library crate：供 bin（main.rs）与集成测试（tests/）共用。
pub mod auth;
pub mod bootstrap;
pub mod config;
pub mod db;
pub mod entity;
pub mod error;
pub mod handlers;
pub mod services;
pub mod state;
pub mod utils;
pub mod workers;

use axum::{
    extract::DefaultBodyLimit,
    routing::{get, patch, post, put},
    Router,
};
use tower_http::{
    cors::{Any, CorsLayer},
    trace::TraceLayer,
};

use crate::state::AppState;

/// 装配整个应用（main 与集成测试共用）。传入已构造好的 AppState。
pub fn build_app(state: AppState) -> Router {
    let upload_limit = state.config.max_upload_bytes + 1024 * 1024;
    // CORS：设置了 ALLOWED_ORIGINS 用白名单，否则 permissive（仅限开发）
    let cors = match &state.config.allowed_origins {
        None => CorsLayer::permissive(),
        Some(origins) => {
            let parsed: Vec<axum::http::HeaderValue> = origins
                .iter()
                .filter_map(|o| match o.parse() {
                    Ok(v) => Some(v),
                    Err(_) => {
                        tracing::warn!(origin = %o, "ALLOWED_ORIGINS 含无法解析的项，已忽略");
                        None
                    }
                })
                .collect();
            CorsLayer::new()
                .allow_origin(parsed)
                .allow_methods(Any)
                .allow_headers(Any)
        }
    };
    let api = Router::new()
        .route("/health", get(handlers::health::ping))
        .route("/auth/register", post(handlers::auth::register))
        .route("/auth/login", post(handlers::auth::login))
        .route(
            "/auth/me",
            get(handlers::auth::me).patch(handlers::auth::update_me),
        )
        .route("/auth/me/password", post(handlers::auth::change_password))
        .route("/auth/switch-org", post(handlers::auth::switch_org))
        .route(
            "/auth/me/preferences",
            patch(handlers::auth::update_preferences),
        )
        .route("/users", get(handlers::members::search_users))
        .route(
            "/git-tokens",
            get(handlers::git_tokens::list_tokens).post(handlers::git_tokens::create_token),
        )
        .route(
            "/git-tokens/:id",
            axum::routing::delete(handlers::git_tokens::delete_token),
        )
        .route(
            "/projects/:id/repos",
            get(handlers::repos::list_repos).post(handlers::repos::create_repo),
        )
        .route(
            "/projects/:id/repos/import",
            post(handlers::repos::import_repo),
        )
        .route(
            "/repos/:id",
            get(handlers::repos::get_repo)
                .patch(handlers::repos::update_repo)
                .delete(handlers::repos::delete_repo),
        )
        .route(
            "/repos/:id/branches",
            get(handlers::repos::list_branches)
                .post(handlers::repos::create_branch)
                .delete(handlers::repos::delete_branch),
        )
        .route("/repos/:id/commits", get(handlers::repos::list_commits))
        .route("/repos/:id/commits/:sha", get(handlers::repos::get_commit))
        .route("/repos/:id/tree", get(handlers::repos::get_tree))
        .route("/repos/:id/tree-rich", get(handlers::repos::get_tree_rich))
        .route("/repos/:id/compare", get(handlers::repos::compare))
        .route("/repos/:id/overview", get(handlers::repos::repo_overview))
        .route("/repos/:id/languages", get(handlers::repos::language_stats))
        .route(
            "/repos/:id/contributors",
            get(handlers::repos::contributors),
        )
        .route(
            "/repos/:id/protection",
            get(handlers::branch_protection::list_rules).put(handlers::branch_protection::put_rule),
        )
        .route(
            "/repos/:id/protection/:rule_id",
            axum::routing::delete(handlers::branch_protection::delete_rule),
        )
        .route("/repos/:id/blob", get(handlers::repos::get_blob))
        .route("/repos/:id/readme", get(handlers::repos::get_readme))
        .route("/repos/:id/tags", get(handlers::repos::list_tags))
        .route("/repos/:id/blame", get(handlers::repos::get_blame))
        .route(
            "/repos/:id/file-history",
            get(handlers::repos::file_history),
        )
        .route("/repos/:id/files", get(handlers::repos::list_files))
        // iter/17 单仓代码搜索（git grep）
        .route("/repos/:id/search", get(handlers::repos::code_search))
        // iter/17 仓库订阅 watch
        .route(
            "/repos/:id/watch",
            get(handlers::repos::get_watch_status)
                .post(handlers::repos::watch_repo)
                .delete(handlers::repos::unwatch_repo),
        )
        // iter/17 发布 Release
        .route(
            "/repos/:id/releases",
            get(handlers::releases::list_releases).post(handlers::releases::create_release),
        )
        .route(
            "/releases/:id",
            get(handlers::releases::get_release)
                .patch(handlers::releases::update_release)
                .delete(handlers::releases::delete_release),
        )
        // global search
        .route("/search", get(handlers::search::search))
        // 统一 @ 引用系统
        .route(
            "/projects/:id/mention-search",
            get(handlers::references::mention_search),
        )
        .route("/references/resolve", get(handlers::references::resolve_refs))
        .route("/references/backlinks", get(handlers::references::backlinks))
        // audit logs
        .route("/audit-logs", get(handlers::audit::list_audit_logs))
        // LLM 配置（super_admin）
        .route(
            "/llm/providers",
            get(handlers::llm_admin::list_providers).post(handlers::llm_admin::create_provider),
        )
        .route(
            "/llm/providers/:id",
            patch(handlers::llm_admin::update_provider)
                .delete(handlers::llm_admin::delete_provider),
        )
        .route(
            "/llm/models",
            get(handlers::llm_admin::list_models).post(handlers::llm_admin::create_model),
        )
        .route(
            "/llm/models/:id",
            patch(handlers::llm_admin::update_model).delete(handlers::llm_admin::delete_model),
        )
        .route(
            "/llm/providers/:id/test",
            post(handlers::llm_admin::test_provider),
        )
        .route(
            "/llm/providers/:id/models",
            get(handlers::llm_admin::list_provider_models),
        )
        // 系统参数（super_admin）：AI 限流等全局配置
        .route(
            "/system-settings",
            get(handlers::system_settings::list_settings)
                .put(handlers::system_settings::put_setting),
        )
        .route("/ai/work-item-draft", post(handlers::ai::work_item_draft))
        .route(
            "/ai/work-item-breakdown",
            post(handlers::ai::work_item_breakdown),
        )
        .route("/ai/design-config", get(handlers::ai_proxy::design_config))
        .route("/ai/llm-proxy/*rest", post(handlers::ai_proxy::llm_proxy))
        // AI 对话聊天
        .route(
            "/ai-chat/conversations",
            get(handlers::ai_chat::list_conversations).post(handlers::ai_chat::create_conversation),
        )
        .route(
            "/ai-chat/conversations/:id",
            get(handlers::ai_chat::get_conversation)
                .patch(handlers::ai_chat::update_conversation)
                .delete(handlers::ai_chat::delete_conversation),
        )
        .route(
            "/ai-chat/conversations/:id/stream",
            post(handlers::ai_chat::chat_stream),
        )
        .route(
            "/ai-chat/conversations/:id/image",
            post(handlers::ai_chat::generate_image),
        )
        .route(
            "/ai-chat/conversations/:id/video",
            post(handlers::ai_chat::create_video),
        )
        .route(
            "/ai-chat/videos/:video_id/status",
            get(handlers::ai_chat::poll_video),
        )
        // admin: 用户管理（super_admin）
        .route(
            "/admin/users",
            get(handlers::admin_users::list_users).post(handlers::admin_users::create_user),
        )
        .route(
            "/admin/users/:id",
            patch(handlers::admin_users::update_user),
        )
        // admin: outbound emails
        .route(
            "/admin/outbound-emails",
            get(handlers::admin::list_outbound_emails),
        )
        .route(
            "/admin/outbound-emails/summary",
            get(handlers::admin::outbound_email_summary),
        )
        // admin: role definitions
        .route(
            "/admin/role-definitions",
            get(handlers::role_definitions::list_role_definitions)
                .post(handlers::role_definitions::create_role_definition),
        )
        .route(
            "/admin/role-definitions/:id",
            patch(handlers::role_definitions::update_role_definition)
                .delete(handlers::role_definitions::delete_role_definition),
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
        // organizations
        .route(
            "/organizations",
            get(handlers::organizations::list_my_orgs)
                .post(handlers::organizations::create_org),
        )
        .route(
            "/organizations/:id",
            patch(handlers::organizations::update_org),
        )
        .route(
            "/organizations/:id/members",
            get(handlers::organizations::list_members),
        )
        .route(
            "/organizations/:id/members/:user_id",
            axum::routing::patch(handlers::organizations::update_member_role)
                .delete(handlers::organizations::remove_member),
        )
        .route(
            "/organizations/:id/invites",
            get(handlers::organizations::list_invites)
                .post(handlers::organizations::create_invite),
        )
        .route(
            "/organizations/:id/invites/:invite_id",
            axum::routing::delete(handlers::organizations::delete_invite),
        )
        .route(
            "/organizations/join",
            post(handlers::organizations::join_by_invite),
        )
        .route(
            "/organizations/open",
            get(handlers::organizations::list_open_orgs),
        )
        .route(
            "/organizations/invite-info",
            get(handlers::organizations::invite_info),
        )
        .route(
            "/organizations/:id/join-open",
            post(handlers::organizations::join_open_org),
        )
        // project role overrides
        .route(
            "/projects/:id/role-overrides",
            get(handlers::project_roles::list_overrides),
        )
        .route(
            "/projects/:id/role-overrides/:role_def_id",
            put(handlers::project_roles::upsert_override)
                .delete(handlers::project_roles::delete_override),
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
        // AI 拆解结果批量挂到父 Story 下
        .route(
            "/work-items/batch",
            post(handlers::work_items::batch_create_work_items),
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
        // story review state machine
        .route(
            "/work-items/:id/review/submit",
            post(handlers::work_items_review::submit_review),
        )
        .route(
            "/work-items/:id/review/approve",
            post(handlers::work_items_review::approve_review),
        )
        // work item links
        .route(
            "/work-items/:id/links",
            get(handlers::work_item_links::list_links).post(handlers::work_item_links::add_link),
        )
        .route(
            "/work-item-links/:link_id",
            axum::routing::delete(handlers::work_item_links::delete_link),
        )
        // work item commits (iter/7 M3)
        .route(
            "/work-items/:id/commits",
            get(handlers::work_items::list_work_item_commits),
        )
        // ===== Pull Requests (M4) =====
        .route(
            "/repos/:id/pulls",
            get(handlers::pulls::list_pulls).post(handlers::pulls::create_pull),
        )
        .route(
            "/pulls/:id",
            get(handlers::pulls::get_pull).patch(handlers::pulls::update_pull),
        )
        .route("/pulls/:id/commits", get(handlers::pulls::pull_commits))
        .route("/pulls/:id/diff", get(handlers::pulls::pull_diff))
        .route("/pulls/:id/reviews", post(handlers::pulls::create_review))
        .route(
            "/pulls/:id/comments",
            get(handlers::pulls::list_comments).post(handlers::pulls::create_comment),
        )
        .route("/pulls/:id/merge", post(handlers::pulls::merge_pull))
        .route("/pulls/:id/ai-summary", post(handlers::ai::pr_summary))
        .route(
            "/pr-comments/:comment_id",
            patch(handlers::pulls::set_comment_resolved),
        )
        // test cases
        .route(
            "/projects/:id/test-cases",
            get(handlers::test_cases::list_test_cases).post(handlers::test_cases::create_test_case),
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
            "/test-cases/:id/review/submit",
            post(handlers::test_cases_review::submit_review),
        )
        .route(
            "/test-cases/:id/review/approve",
            post(handlers::test_cases_review::approve_review),
        )
        .route(
            "/test-cases/:id/bugs",
            get(handlers::test_cases::list_test_case_bugs),
        )
        // documents
        .route(
            "/projects/:id/documents",
            get(handlers::documents::list_documents).post(handlers::documents::create_document),
        )
        .route(
            "/projects/:id/documents/upload",
            post(handlers::documents::upload_document_file),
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
            patch(handlers::comments::update_comment).delete(handlers::comments::delete_comment),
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
            get(handlers::drawings::list_drawing_links).post(handlers::drawings::add_drawing_link),
        )
        .route(
            "/drawings/:drw_id/links/:target_type/:target_id",
            axum::routing::delete(handlers::drawings::remove_drawing_link),
        )
        .route(
            "/work-items/:id/drawings",
            get(handlers::drawings::list_work_item_drawings),
        )
        .route(
            "/drawings/:id/thumbnail",
            post(handlers::drawings::upload_thumbnail).get(handlers::drawings::get_thumbnail),
        )
        // designs（内置 OpenPencil 设计稿）
        .route(
            "/projects/:id/designs",
            get(handlers::designs::list_designs).post(handlers::designs::create_design),
        )
        .route(
            "/designs/:id",
            get(handlers::designs::get_design)
                .patch(handlers::designs::update_design)
                .delete(handlers::designs::delete_design),
        )
        .route(
            "/designs/:id/thumbnail",
            post(handlers::designs::upload_thumbnail).get(handlers::designs::get_thumbnail),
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
        .with_state(state.clone());

    let git_router = handlers::git_http::router().with_state(state.clone());
    Router::new()
        .nest("/api", api)
        .nest("/git", git_router)
        .layer(cors)
        .layer(TraceLayer::new_for_http())
}
