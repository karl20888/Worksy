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
        // ============ iter/1 产品文档 ============
        // projects 增加 next_requirement_seq（对齐 next_work_item_seq 模式）
        "ALTER TABLE projects ADD COLUMN IF NOT EXISTS next_requirement_seq BIGINT NOT NULL DEFAULT 1",

        // requirements 主表
        r#"CREATE TABLE IF NOT EXISTS requirements (
            id           BIGSERIAL PRIMARY KEY,
            org_id       BIGINT      NOT NULL DEFAULT 1,
            project_id   BIGINT      NOT NULL REFERENCES projects(id),
            key          VARCHAR(64) NOT NULL UNIQUE,
            title        VARCHAR(255) NOT NULL,
            content      TEXT,
            status       VARCHAR(32) NOT NULL DEFAULT 'draft',
            priority     VARCHAR(8)  NOT NULL DEFAULT 'p2',
            author_id    BIGINT      NOT NULL REFERENCES users(id),
            extras       JSONB       NOT NULL DEFAULT '{}'::jsonb,
            created_at   TIMESTAMPTZ NOT NULL,
            updated_at   TIMESTAMPTZ NOT NULL,
            deleted_at   TIMESTAMPTZ
        )"#,
        "CREATE INDEX IF NOT EXISTS requirements_project_status_idx ON requirements(project_id, status) WHERE deleted_at IS NULL",
        "CREATE INDEX IF NOT EXISTS requirements_author_idx ON requirements(author_id)",

        // requirement_reviews 评审动作时间线
        r#"CREATE TABLE IF NOT EXISTS requirement_reviews (
            id              BIGSERIAL PRIMARY KEY,
            requirement_id  BIGINT      NOT NULL REFERENCES requirements(id),
            actor_id        BIGINT      NOT NULL REFERENCES users(id),
            action          VARCHAR(32) NOT NULL,
            reason          TEXT,
            created_at      TIMESTAMPTZ NOT NULL
        )"#,
        "CREATE INDEX IF NOT EXISTS req_reviews_req_time_idx ON requirement_reviews(requirement_id, created_at DESC)",

        // requirement_revisions 版本快照（本期建表占位，不强用）
        r#"CREATE TABLE IF NOT EXISTS requirement_revisions (
            id              BIGSERIAL PRIMARY KEY,
            requirement_id  BIGINT      NOT NULL REFERENCES requirements(id),
            title           VARCHAR(255) NOT NULL,
            content         TEXT,
            snapshotted_by  BIGINT      NOT NULL REFERENCES users(id),
            note            TEXT,
            created_at      TIMESTAMPTZ NOT NULL
        )"#,
        "CREATE INDEX IF NOT EXISTS req_revisions_req_time_idx ON requirement_revisions(requirement_id, created_at DESC)",

        // requirement_story_links 多对多 ↔ Story
        r#"CREATE TABLE IF NOT EXISTS requirement_story_links (
            requirement_id  BIGINT      NOT NULL REFERENCES requirements(id),
            work_item_id    BIGINT      NOT NULL REFERENCES work_items(id),
            linked_by       BIGINT      NOT NULL REFERENCES users(id),
            created_at      TIMESTAMPTZ NOT NULL,
            PRIMARY KEY (requirement_id, work_item_id)
        )"#,
        "CREATE INDEX IF NOT EXISTS req_story_links_wi_idx ON requirement_story_links(work_item_id)",

        // wiki_pages 项目级 Wiki 固定 5 页
        r#"CREATE TABLE IF NOT EXISTS wiki_pages (
            id           BIGSERIAL PRIMARY KEY,
            project_id   BIGINT       NOT NULL REFERENCES projects(id),
            slug         VARCHAR(64)  NOT NULL,
            title        VARCHAR(255) NOT NULL,
            content      TEXT,
            updated_by   BIGINT       REFERENCES users(id),
            created_at   TIMESTAMPTZ  NOT NULL,
            updated_at   TIMESTAMPTZ  NOT NULL
        )"#,
        "CREATE UNIQUE INDEX IF NOT EXISTS wiki_pages_project_slug_uq ON wiki_pages(project_id, slug)",
        // P5 兜底：补 org_id / deleted_at 以对齐 CLAUDE.md「所有业务表」约定
        "ALTER TABLE wiki_pages ADD COLUMN IF NOT EXISTS org_id BIGINT NOT NULL DEFAULT 1",
        "ALTER TABLE wiki_pages ADD COLUMN IF NOT EXISTS deleted_at TIMESTAMPTZ",
        "ALTER TABLE requirement_reviews ADD COLUMN IF NOT EXISTS org_id BIGINT NOT NULL DEFAULT 1",
        "ALTER TABLE requirement_revisions ADD COLUMN IF NOT EXISTS org_id BIGINT NOT NULL DEFAULT 1",
        "ALTER TABLE requirement_story_links ADD COLUMN IF NOT EXISTS org_id BIGINT NOT NULL DEFAULT 1",

        // ============ iter/2 测试端 ============
        // projects 加 next_test_case_seq
        "ALTER TABLE projects ADD COLUMN IF NOT EXISTS next_test_case_seq BIGINT NOT NULL DEFAULT 1",

        // work_items 加 bug_status（Bug 专属 5 态；nullable，仅 type='bug' 使用）
        "ALTER TABLE work_items ADD COLUMN IF NOT EXISTS bug_status VARCHAR(32)",
        "CREATE INDEX IF NOT EXISTS work_items_bug_status_idx ON work_items(bug_status) WHERE bug_status IS NOT NULL",

        // test_cases 主表
        r#"CREATE TABLE IF NOT EXISTS test_cases (
            id              BIGSERIAL PRIMARY KEY,
            org_id          BIGINT       NOT NULL DEFAULT 1,
            project_id      BIGINT       NOT NULL REFERENCES projects(id),
            key             VARCHAR(64)  NOT NULL UNIQUE,
            title           VARCHAR(255) NOT NULL,
            priority        VARCHAR(8)   NOT NULL DEFAULT 'p2',
            module          VARCHAR(64),
            preconditions   TEXT,
            steps           JSONB        NOT NULL DEFAULT '[]'::jsonb,
            postconditions  TEXT,
            status          VARCHAR(32)  NOT NULL DEFAULT 'active',
            author_id       BIGINT       NOT NULL REFERENCES users(id),
            created_at      TIMESTAMPTZ  NOT NULL,
            updated_at      TIMESTAMPTZ  NOT NULL,
            deleted_at      TIMESTAMPTZ
        )"#,
        "CREATE INDEX IF NOT EXISTS test_cases_project_status_idx ON test_cases(project_id, status) WHERE deleted_at IS NULL",
        "CREATE INDEX IF NOT EXISTS test_cases_project_module_idx ON test_cases(project_id, module)",

        // test_case_story_links 多对多
        r#"CREATE TABLE IF NOT EXISTS test_case_story_links (
            test_case_id BIGINT      NOT NULL REFERENCES test_cases(id),
            work_item_id BIGINT      NOT NULL REFERENCES work_items(id),
            org_id       BIGINT      NOT NULL DEFAULT 1,
            linked_by    BIGINT      NOT NULL REFERENCES users(id),
            created_at   TIMESTAMPTZ NOT NULL,
            PRIMARY KEY (test_case_id, work_item_id)
        )"#,
        "CREATE INDEX IF NOT EXISTS tc_story_links_wi_idx ON test_case_story_links(work_item_id)",

        // test_runs 执行记录
        r#"CREATE TABLE IF NOT EXISTS test_runs (
            id            BIGSERIAL PRIMARY KEY,
            org_id        BIGINT      NOT NULL DEFAULT 1,
            project_id    BIGINT      NOT NULL REFERENCES projects(id),
            test_case_id  BIGINT      NOT NULL REFERENCES test_cases(id),
            iteration_id  BIGINT      REFERENCES iterations(id),
            result        VARCHAR(32) NOT NULL,
            runner_id     BIGINT      NOT NULL REFERENCES users(id),
            executed_at   TIMESTAMPTZ NOT NULL,
            duration_ms   INTEGER,
            note          TEXT,
            bug_id        BIGINT      REFERENCES work_items(id),
            created_at    TIMESTAMPTZ NOT NULL
        )"#,
        "CREATE INDEX IF NOT EXISTS test_runs_case_time_idx ON test_runs(test_case_id, executed_at DESC)",
        "CREATE INDEX IF NOT EXISTS test_runs_iteration_idx ON test_runs(iteration_id) WHERE iteration_id IS NOT NULL",
        "CREATE INDEX IF NOT EXISTS test_runs_project_result_idx ON test_runs(project_id, result)",
        "CREATE INDEX IF NOT EXISTS test_runs_runner_idx ON test_runs(runner_id)",
        "CREATE INDEX IF NOT EXISTS test_runs_bug_idx ON test_runs(bug_id) WHERE bug_id IS NOT NULL",

        // 收紧/统一 VARCHAR 宽度(对齐其它表 status 列)
        "ALTER TABLE test_cases ALTER COLUMN status TYPE VARCHAR(32)",
        "ALTER TABLE test_runs ALTER COLUMN result TYPE VARCHAR(32)",

        // P6 兜底：把老 type='bug' 工作项的 status 映射到 bug_status
        r#"UPDATE work_items SET bug_status =
              CASE status
                WHEN 'backlog'   THEN 'open'
                WHEN 'doing'     THEN 'in_progress'
                WHEN 'reviewing' THEN 'fixed'
                WHEN 'done'      THEN 'closed'
                ELSE 'open'
              END
           WHERE type = 'bug' AND bug_status IS NULL"#,

        // ============ iter/3 Excalidraw 画板 ============
        "ALTER TABLE projects ADD COLUMN IF NOT EXISTS next_drawing_seq BIGINT NOT NULL DEFAULT 1",

        r#"CREATE TABLE IF NOT EXISTS drawings (
            id              BIGSERIAL PRIMARY KEY,
            org_id          BIGINT       NOT NULL DEFAULT 1,
            project_id      BIGINT       NOT NULL REFERENCES projects(id),
            key             VARCHAR(64)  NOT NULL UNIQUE,
            title           VARCHAR(255) NOT NULL DEFAULT '未命名画板',
            content_json    JSONB        NOT NULL DEFAULT '{}'::jsonb,
            thumbnail_path  VARCHAR(255),
            author_id       BIGINT       NOT NULL REFERENCES users(id),
            created_at      TIMESTAMPTZ  NOT NULL,
            updated_at      TIMESTAMPTZ  NOT NULL,
            deleted_at      TIMESTAMPTZ
        )"#,
        "CREATE INDEX IF NOT EXISTS drawings_project_idx ON drawings(project_id) WHERE deleted_at IS NULL",
        "CREATE INDEX IF NOT EXISTS drawings_author_idx ON drawings(author_id)",

        r#"CREATE TABLE IF NOT EXISTS drawing_revisions (
            id                 BIGSERIAL PRIMARY KEY,
            org_id             BIGINT       NOT NULL DEFAULT 1,
            drawing_id         BIGINT       NOT NULL REFERENCES drawings(id),
            title_snap         VARCHAR(255) NOT NULL,
            content_json_snap  JSONB        NOT NULL,
            snapshotted_by     BIGINT       NOT NULL REFERENCES users(id),
            note               TEXT,
            created_at         TIMESTAMPTZ  NOT NULL
        )"#,
        "CREATE INDEX IF NOT EXISTS drawing_revisions_drawing_time_idx ON drawing_revisions(drawing_id, created_at DESC)",

        r#"CREATE TABLE IF NOT EXISTS drawing_links (
            drawing_id   BIGINT       NOT NULL REFERENCES drawings(id),
            target_type  VARCHAR(32)  NOT NULL,
            target_id    BIGINT       NOT NULL,
            org_id       BIGINT       NOT NULL DEFAULT 1,
            linked_by    BIGINT       NOT NULL REFERENCES users(id),
            created_at   TIMESTAMPTZ  NOT NULL,
            PRIMARY KEY (drawing_id, target_type, target_id)
        )"#,
        "CREATE INDEX IF NOT EXISTS drawing_links_target_idx ON drawing_links(target_type, target_id)",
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
    let thumb_dir = std::path::PathBuf::from(upload_dir).join("drawing-thumbnails");
    std::fs::create_dir_all(&thumb_dir)?;
    Ok(())
}
