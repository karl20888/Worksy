use sea_orm::{
    ActiveModelTrait, ActiveValue::Set, ConnectionTrait, DatabaseConnection, EntityTrait,
    PaginatorTrait, Schema,
};
use std::path::Path;

use crate::{
    entity::{
        attachment, document, document_revision, iteration, notification, organization,
        outbound_email, project, project_member, user, work_item,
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
    ];

    for mut stmt in entities {
        stmt.if_not_exists();
        db.execute(backend.build(&stmt)).await?;
    }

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
