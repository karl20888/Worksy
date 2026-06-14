use sea_orm::{ColumnTrait, EntityTrait, QueryFilter};
use serde_json::Value as JsonValue;

use crate::{entity::repo_watcher, services::notify, state::AppState};

/// 给某仓库的所有订阅者（watch）派发一条通知（fire-and-forget）。
/// 排除 `exclude_user_id`（通常是触发动作的人，自己不通知自己）。
/// 任一环节失败只打日志，绝不影响主业务路径。
pub async fn notify_watchers(
    state: &AppState,
    repo_id: i64,
    exclude_user_id: i64,
    kind: &str,
    title: &str,
    body: Option<&str>,
    payload: JsonValue,
) {
    let watchers = match repo_watcher::Entity::find()
        .filter(repo_watcher::Column::RepoId.eq(repo_id))
        .all(&state.db)
        .await
    {
        Ok(w) => w,
        Err(e) => {
            tracing::warn!("加载仓库订阅者失败 repo_id={repo_id}: {e}");
            return;
        }
    };
    for w in watchers {
        if w.user_id == exclude_user_id {
            continue;
        }
        let email = notify::lookup_email(&state.db, w.user_id).await;
        let _ = state
            .notifier
            .emit(
                &state.db,
                w.user_id,
                kind,
                title,
                body,
                payload.clone(),
                email.as_deref(),
            )
            .await;
    }
}
