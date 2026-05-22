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
