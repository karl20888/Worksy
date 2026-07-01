use axum::{
    extract::{Query, State},
    Json,
};
use chrono::{Duration as ChronoDuration, NaiveDate};
use sea_orm::{
    ColumnTrait, EntityTrait, JoinType, PaginatorTrait, QueryFilter, QueryOrder, QuerySelect,
    RelationTrait,
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

use crate::{
    auth::{middleware::CurrentUser, project_role::ensure_member},
    entity::{
        iteration, project,
        project_member::{self},
        user, work_item,
    },
    error::{ApiError, ApiResult},
    state::AppState,
};

// ============ Overview ============

#[derive(Debug, Serialize)]
pub struct OverviewProjectRow {
    pub id: i64,
    pub key: String,
    pub name: String,
    pub status: String,
    pub member_count: u64,
    pub total: u64,
    pub backlog: u64,
    pub doing: u64,
    pub reviewing: u64,
    pub done: u64,
    pub bug_open: u64,
    pub progress: f32,
    pub current_iteration: Option<CurrentIterationBrief>,
}

#[derive(Debug, Serialize)]
pub struct CurrentIterationBrief {
    pub id: i64,
    pub name: String,
    pub start_date: NaiveDate,
    pub end_date: NaiveDate,
    pub status: String,
}

#[derive(Debug, Serialize)]
pub struct OverviewResponse {
    pub projects: Vec<OverviewProjectRow>,
    pub totals: OverviewTotals,
}

#[derive(Debug, Serialize)]
pub struct OverviewTotals {
    pub projects: u64,
    pub total_work_items: u64,
    pub done: u64,
    pub open_bugs: u64,
    pub progress: f32,
}

pub async fn overview(
    State(state): State<AppState>,
    user: CurrentUser,
) -> ApiResult<Json<OverviewResponse>> {
    // 按当前组织范围看该项目（super_admin 也受组织 scoping）
    let projects: Vec<project::Model> = if user.is_super_admin() {
        project::Entity::find()
            .filter(project::Column::DeletedAt.is_null())
            .filter(project::Column::OrgId.eq(user.org_id))
            .order_by_desc(project::Column::UpdatedAt)
            .all(&state.db)
            .await?
    } else {
        project::Entity::find()
            .filter(project::Column::DeletedAt.is_null())
            .filter(project::Column::OrgId.eq(user.org_id))
            .join(JoinType::InnerJoin, project::Relation::Members.def())
            .filter(project_member::Column::UserId.eq(user.id))
            .order_by_desc(project::Column::UpdatedAt)
            .all(&state.db)
            .await?
    };

    let mut rows = Vec::with_capacity(projects.len());
    let mut totals = OverviewTotals {
        projects: projects.len() as u64,
        total_work_items: 0,
        done: 0,
        open_bugs: 0,
        progress: 0.0,
    };

    for p in projects {
        let items = work_item::Entity::find()
            .filter(work_item::Column::ProjectId.eq(p.id))
            .filter(work_item::Column::DeletedAt.is_null())
            .all(&state.db)
            .await?;
        let mut backlog = 0u64;
        let mut doing = 0u64;
        let mut reviewing = 0u64;
        let mut done = 0u64;
        let mut bug_open = 0u64;
        for it in &items {
            match it.status.as_str() {
                "backlog" => backlog += 1,
                "doing" => doing += 1,
                "reviewing" => reviewing += 1,
                "done" => done += 1,
                _ => {}
            }
            if it.r#type == "bug" && it.status != "done" {
                bug_open += 1;
            }
        }
        let total = items.len() as u64;
        let progress = if total == 0 {
            0.0
        } else {
            (done as f32) * 100.0 / (total as f32)
        };

        let current_iter = iteration::Entity::find()
            .filter(iteration::Column::ProjectId.eq(p.id))
            .filter(iteration::Column::Status.eq("active"))
            .one(&state.db)
            .await?
            .or(iteration::Entity::find()
                .filter(iteration::Column::ProjectId.eq(p.id))
                .order_by_desc(iteration::Column::StartDate)
                .one(&state.db)
                .await?);

        let member_count = project_member::Entity::find()
            .filter(project_member::Column::ProjectId.eq(p.id))
            .count(&state.db)
            .await?;

        totals.total_work_items += total;
        totals.done += done;
        totals.open_bugs += bug_open;

        rows.push(OverviewProjectRow {
            id: p.id,
            key: p.key,
            name: p.name,
            status: p.status,
            member_count,
            total,
            backlog,
            doing,
            reviewing,
            done,
            bug_open,
            progress,
            current_iteration: current_iter.map(|i| CurrentIterationBrief {
                id: i.id,
                name: i.name,
                start_date: i.start_date,
                end_date: i.end_date,
                status: i.status,
            }),
        });
    }

    totals.progress = if totals.total_work_items == 0 {
        0.0
    } else {
        (totals.done as f32) * 100.0 / (totals.total_work_items as f32)
    };

    Ok(Json(OverviewResponse {
        projects: rows,
        totals,
    }))
}

// ============ Gantt ============

#[derive(Debug, Deserialize)]
pub struct GanttQuery {
    /// "project" | "user" | "org"
    pub scope: String,
    /// project scope 必填项目 id；user scope 选填用户 id（默认自己）
    pub id: Option<i64>,
    /// 可选：仅返回某个迭代内的
    pub iteration_id: Option<i64>,
}

#[derive(Debug, Serialize)]
pub struct GanttRow {
    pub id: String,
    pub label: String,
    pub bars: Vec<GanttBar>,
}

#[derive(Debug, Serialize)]
pub struct GanttBar {
    pub id: i64,
    pub key: String,
    pub title: String,
    pub start: NaiveDate,
    pub end: NaiveDate,
    pub r#type: String,
    pub status: String,
    pub priority: String,
    pub assignee_id: Option<i64>,
    pub project_id: i64,
    pub project_key: String,
}

#[derive(Debug, Serialize)]
pub struct GanttResponse {
    pub rows: Vec<GanttRow>,
    pub min_date: Option<NaiveDate>,
    pub max_date: Option<NaiveDate>,
}

pub async fn gantt(
    State(state): State<AppState>,
    user: CurrentUser,
    Query(q): Query<GanttQuery>,
) -> ApiResult<Json<GanttResponse>> {
    // 1) 加载工作项 + 项目，按 scope 过滤
    let mut wi_query = work_item::Entity::find()
        .filter(work_item::Column::DeletedAt.is_null())
        .filter(work_item::Column::StartDate.is_not_null())
        .filter(work_item::Column::DueDate.is_not_null());

    match q.scope.as_str() {
        "project" => {
            let project_id = q.id.ok_or(ApiError::BadRequest("缺少 project id".into()))?;
            ensure_member(&state.db, project_id, &user).await?;
            wi_query = wi_query.filter(work_item::Column::ProjectId.eq(project_id));
        }
        "user" => {
            let target_user = q.id.unwrap_or(user.id);
            // 仅 super_admin 可查别人；其他人只看自己
            if target_user != user.id && !user.is_super_admin() {
                return Err(ApiError::Forbidden);
            }
            wi_query = wi_query.filter(work_item::Column::AssigneeId.eq(target_user));
            // 还要限制项目可见：非 super_admin 仅自己加入的项目
            if !user.is_super_admin() {
                wi_query = wi_query
                    .join(JoinType::InnerJoin, work_item::Relation::Project.def())
                    .join(JoinType::InnerJoin, project::Relation::Members.def())
                    .filter(project_member::Column::UserId.eq(user.id));
            }
        }
        "org" => {
            if !user.is_super_admin() {
                return Err(ApiError::Forbidden);
            }
        }
        _ => return Err(ApiError::BadRequest("非法的 scope".into())),
    }
    if let Some(iter_id) = q.iteration_id {
        wi_query = wi_query.filter(work_item::Column::IterationId.eq(iter_id));
    }

    let items = wi_query.all(&state.db).await?;
    if items.is_empty() {
        return Ok(Json(GanttResponse {
            rows: vec![],
            min_date: None,
            max_date: None,
        }));
    }

    // 2) 取项目 key 映射
    let project_ids: Vec<i64> = items.iter().map(|i| i.project_id).collect::<Vec<_>>();
    let projects = project::Entity::find()
        .filter(project::Column::Id.is_in(project_ids))
        .all(&state.db)
        .await?;
    let proj_map: HashMap<i64, project::Model> = projects.into_iter().map(|p| (p.id, p)).collect();

    // 3) 按 scope 决定按谁分组
    //    project / org: 行=经办人；user: 行=项目
    let mut min_date: Option<NaiveDate> = None;
    let mut max_date: Option<NaiveDate> = None;

    let bars: Vec<(
        String, /* group_key */
        String, /* label */
        GanttBar,
    )> = items
        .into_iter()
        .filter_map(|it| {
            let start = it.start_date?;
            let end = it.due_date?;
            min_date = Some(min_date.map_or(start, |m| m.min(start)));
            max_date = Some(max_date.map_or(end, |m| m.max(end)));
            let proj = proj_map.get(&it.project_id);
            let proj_key = proj.map(|p| p.key.clone()).unwrap_or_default();
            let project_id = it.project_id;
            let (group_key, label) = match q.scope.as_str() {
                "user" => (format!("p:{}", project_id), proj_key.clone()),
                _ => {
                    let assignee = it.assignee_id;
                    match assignee {
                        Some(a) => (format!("u:{}", a), format!("user#{}", a)),
                        None => ("u:none".to_string(), "未分配".to_string()),
                    }
                }
            };
            Some((
                group_key,
                label,
                GanttBar {
                    id: it.id,
                    key: it.key,
                    title: it.title,
                    start,
                    end,
                    r#type: it.r#type,
                    status: it.status,
                    priority: it.priority,
                    assignee_id: it.assignee_id,
                    project_id,
                    project_key: proj_key,
                },
            ))
        })
        .collect();

    // 4) 把 user 标签替换为真实用户名（在 project/org scope 下）
    let mut user_ids: Vec<i64> = bars
        .iter()
        .filter_map(|(g, _, _)| g.strip_prefix("u:").and_then(|s| s.parse::<i64>().ok()))
        .collect();
    user_ids.sort();
    user_ids.dedup();
    let users = if user_ids.is_empty() {
        vec![]
    } else {
        user::Entity::find()
            .filter(user::Column::Id.is_in(user_ids))
            .all(&state.db)
            .await?
    };
    let user_name: HashMap<i64, String> =
        users.into_iter().map(|u| (u.id, u.display_name)).collect();

    // 5) 聚合成行
    let mut row_map: HashMap<String, GanttRow> = HashMap::new();
    for (g, lbl, bar) in bars {
        let label = if let Some(uid_str) = g.strip_prefix("u:") {
            if uid_str == "none" {
                "未分配".to_string()
            } else if let Ok(uid) = uid_str.parse::<i64>() {
                user_name.get(&uid).cloned().unwrap_or(lbl)
            } else {
                lbl
            }
        } else {
            lbl
        };
        row_map
            .entry(g.clone())
            .or_insert_with(|| GanttRow {
                id: g.clone(),
                label: label.clone(),
                bars: vec![],
            })
            .bars
            .push(bar);
    }
    let mut rows: Vec<GanttRow> = row_map.into_values().collect();
    rows.sort_by(|a, b| a.label.cmp(&b.label));

    Ok(Json(GanttResponse {
        rows,
        min_date,
        max_date,
    }))
}

// ============ Burndown ============

#[derive(Debug, Deserialize)]
pub struct BurndownQuery {
    pub iteration_id: i64,
    /// "points"（默认）|"count"；点数维度时若所有项均无故事点，会自动回退为数量维度
    pub unit: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct BurndownResponse {
    pub iteration_id: i64,
    pub start_date: NaiveDate,
    pub end_date: NaiveDate,
    pub total: i64,
    /// 实际生效的单位（可能因数据自动回退）
    pub unit: String,
    pub points: Vec<BurndownPoint>,
}

#[derive(Debug, Serialize)]
pub struct BurndownPoint {
    pub date: NaiveDate,
    pub remaining: i64,
    pub ideal: f32,
}

pub async fn burndown(
    State(state): State<AppState>,
    user: CurrentUser,
    Query(q): Query<BurndownQuery>,
) -> ApiResult<Json<BurndownResponse>> {
    let iter = iteration::Entity::find_by_id(q.iteration_id)
        .one(&state.db)
        .await?
        .ok_or(ApiError::NotFound("迭代"))?;
    ensure_member(&state.db, iter.project_id, &user).await?;

    let items = work_item::Entity::find()
        .filter(work_item::Column::IterationId.eq(q.iteration_id))
        .filter(work_item::Column::DeletedAt.is_null())
        .all(&state.db)
        .await?;

    let total_points: i64 = items
        .iter()
        .map(|it| it.story_point.unwrap_or(0) as i64)
        .sum();
    let total_count: i64 = items.len() as i64;

    // 单位决策：默认 points；明确 count 或点数全为 0 时回退到 count
    let requested = q.unit.as_deref().unwrap_or("points");
    let unit = if requested == "count" || total_points == 0 {
        "count"
    } else {
        "points"
    };
    let total: i64 = if unit == "points" {
        total_points
    } else {
        total_count
    };

    // 累积完成数 / 完成点数：以 status=done 且 updated_at 当天为完成时间（近似）
    let mut done_by_day: HashMap<NaiveDate, i64> = HashMap::new();
    for it in &items {
        if it.status == "done" {
            let day = it.updated_at.date_naive();
            let inc: i64 = if unit == "points" {
                it.story_point.unwrap_or(0) as i64
            } else {
                1
            };
            *done_by_day.entry(day).or_insert(0) += inc;
        }
    }

    let mut points = Vec::new();
    let span_days = (iter.end_date - iter.start_date).num_days().max(1);
    let mut day = iter.start_date;
    let mut cumulative_done: i64 = 0;

    while day <= iter.end_date {
        cumulative_done += done_by_day.get(&day).copied().unwrap_or(0);
        let elapsed = (day - iter.start_date).num_days() as f32;
        let ideal = (total as f32) * (1.0 - elapsed / span_days as f32);
        let remaining = total - cumulative_done;
        points.push(BurndownPoint {
            date: day,
            remaining,
            ideal: ideal.max(0.0),
        });
        day += ChronoDuration::days(1);
    }

    Ok(Json(BurndownResponse {
        iteration_id: iter.id,
        start_date: iter.start_date,
        end_date: iter.end_date,
        total,
        unit: unit.to_string(),
        points,
    }))
}

// ============ Velocity ============

#[derive(Debug, Deserialize)]
pub struct VelocityQuery {
    pub project_id: i64,
    /// 最近 N 个已关闭迭代，默认 6，限制 1-20
    pub limit: Option<u64>,
}

#[derive(Debug, Serialize)]
pub struct VelocityPoint {
    pub iteration_id: i64,
    pub name: String,
    pub start_date: NaiveDate,
    pub end_date: NaiveDate,
    pub committed_points: i64,
    pub completed_points: i64,
}

#[derive(Debug, Serialize)]
pub struct VelocityResponse {
    pub points: Vec<VelocityPoint>,
    /// 最近 3 个迭代的完成点数平均（用于下个 Sprint 容量预测）
    pub average_velocity: f32,
}

pub async fn velocity(
    State(state): State<AppState>,
    user: CurrentUser,
    Query(q): Query<VelocityQuery>,
) -> ApiResult<Json<VelocityResponse>> {
    ensure_member(&state.db, q.project_id, &user).await?;
    let limit = q.limit.unwrap_or(6).clamp(1, 20);

    let mut iterations = iteration::Entity::find()
        .filter(iteration::Column::ProjectId.eq(q.project_id))
        .filter(iteration::Column::Status.eq("closed"))
        .order_by_desc(iteration::Column::EndDate)
        .all(&state.db)
        .await?;
    iterations.truncate(limit as usize);
    // 倒序拿到最近 N 个，再正序展示（时间从左到右）
    iterations.reverse();

    let mut points = Vec::with_capacity(iterations.len());
    for iter in iterations {
        let items = work_item::Entity::find()
            .filter(work_item::Column::IterationId.eq(iter.id))
            .filter(work_item::Column::DeletedAt.is_null())
            .all(&state.db)
            .await?;
        let completed_points: i64 = items
            .iter()
            .filter(|it| it.status == "done")
            .map(|it| it.story_point.unwrap_or(0) as i64)
            .sum();
        let committed_points = iter.committed_points_snapshot.unwrap_or_else(|| {
            // 旧迭代无快照时，用当前总点数兜底
            items
                .iter()
                .map(|it| it.story_point.unwrap_or(0) as i64)
                .sum::<i64>() as i32
        }) as i64;
        points.push(VelocityPoint {
            iteration_id: iter.id,
            name: iter.name,
            start_date: iter.start_date,
            end_date: iter.end_date,
            committed_points,
            completed_points,
        });
    }

    let tail = points.iter().rev().take(3).collect::<Vec<_>>();
    let avg = if tail.is_empty() {
        0.0
    } else {
        let sum: i64 = tail.iter().map(|p| p.completed_points).sum();
        sum as f32 / tail.len() as f32
    };

    Ok(Json(VelocityResponse {
        points,
        average_velocity: avg,
    }))
}

// ============ Bug trend ============

#[derive(Debug, Deserialize)]
pub struct BugTrendQuery {
    pub project_id: i64,
    pub days: Option<i64>,
}

#[derive(Debug, Serialize)]
pub struct BugTrendResponse {
    pub points: Vec<BugTrendPoint>,
}

#[derive(Debug, Serialize)]
pub struct BugTrendPoint {
    pub date: NaiveDate,
    pub created: i64,
    pub resolved: i64,
}

pub async fn bug_trend(
    State(state): State<AppState>,
    user: CurrentUser,
    Query(q): Query<BugTrendQuery>,
) -> ApiResult<Json<BugTrendResponse>> {
    ensure_member(&state.db, q.project_id, &user).await?;

    let days = q.days.unwrap_or(30).clamp(7, 90);
    let today = chrono::Local::now().date_naive();
    let start = today - ChronoDuration::days(days - 1);

    let bugs = work_item::Entity::find()
        .filter(work_item::Column::ProjectId.eq(q.project_id))
        .filter(work_item::Column::Type.eq("bug"))
        .filter(work_item::Column::DeletedAt.is_null())
        .all(&state.db)
        .await?;

    let mut created_by: HashMap<NaiveDate, i64> = HashMap::new();
    let mut resolved_by: HashMap<NaiveDate, i64> = HashMap::new();
    // iter/2 起 Bug 状态读 bug_status（5 态：open/in_progress/fixed/verified/closed）
    // “已解决”语义 = fixed / verified / closed 三态；NULL 视为 open（未解决）
    for b in &bugs {
        let c = b.created_at.date_naive();
        if c >= start {
            *created_by.entry(c).or_insert(0) += 1;
        }
        let bs = b.bug_status.as_deref().unwrap_or("open");
        if matches!(bs, "fixed" | "verified" | "closed") {
            let r = b.updated_at.date_naive();
            if r >= start {
                *resolved_by.entry(r).or_insert(0) += 1;
            }
        }
    }

    let mut points = Vec::new();
    let mut day = start;
    while day <= today {
        points.push(BugTrendPoint {
            date: day,
            created: created_by.get(&day).copied().unwrap_or(0),
            resolved: resolved_by.get(&day).copied().unwrap_or(0),
        });
        day += ChronoDuration::days(1);
    }

    Ok(Json(BugTrendResponse { points }))
}
