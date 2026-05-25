use sea_orm::{
    ActiveModelTrait, ActiveValue::Set, ConnectionTrait, DatabaseConnection, EntityTrait,
    PaginatorTrait, Schema, Statement,
};
use std::path::Path;

use crate::{
    entity::{
        attachment, audit_log, comment, document, document_revision, iteration, notification,
        organization, outbound_email, project, project_member, user, work_item, work_item_link,
    },
    utils::time,
};

/// 启动时尝试创建所有表（IF NOT EXISTS）。
/// 后续 schema 变更引入显式迁移工具。
pub async fn ensure_schema(db: &DatabaseConnection) -> anyhow::Result<()> {
    let backend = db.get_database_backend();
    let schema = Schema::new(backend);

    let entities: Vec<sea_orm::sea_query::TableCreateStatement> = vec![
        schema.create_table_from_entity(organization::Entity),
        schema.create_table_from_entity(user::Entity),
        schema.create_table_from_entity(project::Entity),
        schema.create_table_from_entity(project_member::Entity),
        schema.create_table_from_entity(iteration::Entity),
        schema.create_table_from_entity(work_item::Entity),
        schema.create_table_from_entity(document::Entity),
        schema.create_table_from_entity(document_revision::Entity),
        schema.create_table_from_entity(attachment::Entity),
        schema.create_table_from_entity(notification::Entity),
        schema.create_table_from_entity(outbound_email::Entity),
        schema.create_table_from_entity(comment::Entity),
        schema.create_table_from_entity(audit_log::Entity),
        schema.create_table_from_entity(work_item_link::Entity),
    ];

    for mut stmt in entities {
        stmt.if_not_exists();
        db.execute(backend.build(&stmt)).await?;
    }

    apply_migrations(db).await?;
    Ok(())
}

/// 增量迁移：用 `ALTER TABLE ... ADD COLUMN IF NOT EXISTS` 加新字段，
/// 老库可平滑升级，全部幂等。
async fn apply_migrations(db: &DatabaseConnection) -> anyhow::Result<()> {
    let backend = db.get_database_backend();
    let migrations: &[&str] = &[
        // 敏捷改造 P0+P1
        "ALTER TABLE work_items ADD COLUMN IF NOT EXISTS story_point INTEGER",
        "ALTER TABLE work_items ADD COLUMN IF NOT EXISTS acceptance_criteria TEXT",
        "ALTER TABLE work_items ADD COLUMN IF NOT EXISTS dod_checklist JSONB",
        "ALTER TABLE projects ADD COLUMN IF NOT EXISTS wip_limits JSONB",
        "ALTER TABLE projects ADD COLUMN IF NOT EXISTS dod_template JSONB",
        "ALTER TABLE iterations ADD COLUMN IF NOT EXISTS committed_points_snapshot INTEGER",
        // P2 层级化：parent_id 自引用 + 把老 type='requirement' 迁为 'story'
        "ALTER TABLE work_items ADD COLUMN IF NOT EXISTS parent_id BIGINT",
        "CREATE INDEX IF NOT EXISTS work_items_parent_id_idx ON work_items(parent_id)",
        "UPDATE work_items SET type='story' WHERE type='requirement'",
        // P3 概念归并：把 work_items 里的 type='epic' 迁移到 iterations 表。
        // legacy_epic_id 是一次性桥列，用来对齐"老 epic id ↔ 新 iteration id"。
        "ALTER TABLE iterations ADD COLUMN IF NOT EXISTS legacy_epic_id BIGINT",
        // 1) 每个未迁移的 epic 转成一行 iteration（status=active，默认 14 天时间窗）
        r#"INSERT INTO iterations (project_id, name, goal, status, start_date, end_date, legacy_epic_id, created_at, updated_at)
           SELECT project_id, title, description, 'active',
                  CURRENT_DATE, CURRENT_DATE + INTERVAL '14 days',
                  id, created_at, updated_at
           FROM work_items
           WHERE type='epic' AND deleted_at IS NULL
             AND NOT EXISTS (SELECT 1 FROM iterations WHERE legacy_epic_id = work_items.id)"#,
        // 2) 把所有原本挂在 epic 下的 story 改挂到对应的新 iteration
        r#"UPDATE work_items SET iteration_id = iter.id
           FROM iterations iter
           WHERE work_items.parent_id = iter.legacy_epic_id
             AND work_items.type = 'story'
             AND iter.legacy_epic_id IS NOT NULL"#,
        // 3) 清空 story 的 parent_id（story 不再挂任何父，直接归属 iteration）
        "UPDATE work_items SET parent_id = NULL WHERE type = 'story' AND parent_id IS NOT NULL",
        // 4) 老 epic 工作项软删（数据保留可追溯，但不再出现在业务查询中）
        "UPDATE work_items SET deleted_at = NOW(), updated_at = NOW() WHERE type='epic' AND deleted_at IS NULL",
    ];

    for sql in migrations {
        let stmt = Statement::from_string(backend, sql.to_string());
        db.execute(stmt).await?;
    }

    tracing::info!("schema migrations applied ({} statements)", migrations.len());
    Ok(())
}

/// 种子数据：保证至少有一个默认组织（id=1）。
pub async fn seed_initial(db: &DatabaseConnection) -> anyhow::Result<()> {
    let count = organization::Entity::find().count(db).await?;
    if count == 0 {
        let now = time::now();
        let org = organization::ActiveModel {
            name: Set("默认组织".to_string()),
            created_at: Set(now),
            updated_at: Set(now),
            ..Default::default()
        };
        org.insert(db).await?;
        tracing::info!("已初始化默认组织 (id=1)");
    }
    Ok(())
}

/// 启动时确认上传目录存在。
pub fn ensure_upload_dir(upload_dir: &str) -> anyhow::Result<()> {
    let p = Path::new(upload_dir);
    if !p.exists() {
        std::fs::create_dir_all(p)?;
        tracing::info!("已创建上传目录 {}", upload_dir);
    }
    Ok(())
}
