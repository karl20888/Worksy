use sea_orm::{
    ActiveModelTrait, ActiveValue::Set, ConnectionTrait, DatabaseConnection, EntityTrait,
    PaginatorTrait, Schema, Statement,
};
use std::path::Path;

use crate::{
    entity::{
        ai_conversation, ai_message, attachment, audit_log, comment, document, document_revision,
        iteration, llm_provider, model_config, notification, organization, organization_member,
        outbound_email, project, project_member, role_definition, system_setting, user, work_item,
        work_item_link,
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
        schema.create_table_from_entity(llm_provider::Entity),
        schema.create_table_from_entity(model_config::Entity),
        schema.create_table_from_entity(ai_conversation::Entity),
        schema.create_table_from_entity(ai_message::Entity),
        schema.create_table_from_entity(system_setting::Entity),
    ];

    for mut stmt in entities {
        stmt.if_not_exists();
        db.execute(backend.build(&stmt)).await?;
    }

    apply_migrations(db).await?;
    Ok(())
}

/// PR 三表（pull_requests / pr_reviews / pr_comments）建表与索引。
/// 单独小常量便于单测断言；由 apply_migrations 串入主 migrations 顺序执行。
pub(crate) const PR_MIGRATIONS: &[&str] = &[
    r#"CREATE TABLE IF NOT EXISTS pull_requests (
    id                BIGSERIAL    PRIMARY KEY,
    org_id            BIGINT       NOT NULL DEFAULT 1,
    repo_id           BIGINT       NOT NULL REFERENCES repositories(id),
    number            BIGINT       NOT NULL,
    title             VARCHAR(255) NOT NULL,
    description       TEXT,
    source_branch     VARCHAR(255) NOT NULL,
    target_branch     VARCHAR(255) NOT NULL,
    status            VARCHAR(16)  NOT NULL DEFAULT 'open',
    author_id         BIGINT       NOT NULL REFERENCES users(id),
    work_item_id      BIGINT       REFERENCES work_items(id),
    merged_by         BIGINT       REFERENCES users(id),
    merged_at         TIMESTAMPTZ,
    merge_commit_sha  VARCHAR(64),
    created_at        TIMESTAMPTZ  NOT NULL,
    updated_at        TIMESTAMPTZ  NOT NULL,
    deleted_at        TIMESTAMPTZ
)"#,
    r#"CREATE UNIQUE INDEX IF NOT EXISTS pull_requests_repo_number_uq
    ON pull_requests(repo_id, number)"#,
    r#"CREATE INDEX IF NOT EXISTS pull_requests_repo_status_idx
    ON pull_requests(repo_id, status) WHERE deleted_at IS NULL"#,
    r#"CREATE INDEX IF NOT EXISTS pull_requests_work_item_idx
    ON pull_requests(work_item_id) WHERE work_item_id IS NOT NULL"#,
    r#"CREATE TABLE IF NOT EXISTS pr_reviews (
    id           BIGSERIAL    PRIMARY KEY,
    org_id       BIGINT       NOT NULL DEFAULT 1,
    pr_id        BIGINT       NOT NULL REFERENCES pull_requests(id),
    reviewer_id  BIGINT       NOT NULL REFERENCES users(id),
    state        VARCHAR(32)  NOT NULL,
    body         TEXT,
    created_at   TIMESTAMPTZ  NOT NULL,
    updated_at   TIMESTAMPTZ  NOT NULL,
    deleted_at   TIMESTAMPTZ
)"#,
    r#"CREATE INDEX IF NOT EXISTS pr_reviews_pr_time_idx
    ON pr_reviews(pr_id, created_at DESC)"#,
    r#"CREATE TABLE IF NOT EXISTS pr_comments (
    id           BIGSERIAL    PRIMARY KEY,
    org_id       BIGINT       NOT NULL DEFAULT 1,
    pr_id        BIGINT       NOT NULL REFERENCES pull_requests(id),
    author_id    BIGINT       NOT NULL REFERENCES users(id),
    file_path    VARCHAR(1024),
    line_number  INTEGER,
    commit_sha   VARCHAR(64),
    body         TEXT         NOT NULL,
    created_at   TIMESTAMPTZ  NOT NULL,
    updated_at   TIMESTAMPTZ  NOT NULL,
    deleted_at   TIMESTAMPTZ
)"#,
    r#"CREATE INDEX IF NOT EXISTS pr_comments_pr_time_idx
    ON pr_comments(pr_id, created_at) WHERE deleted_at IS NULL"#,
    r#"CREATE INDEX IF NOT EXISTS pr_comments_pr_file_idx
    ON pr_comments(pr_id, file_path) WHERE file_path IS NOT NULL AND deleted_at IS NULL"#,
    // iter/15：分支保护规则（仓库级，精确分支名）
    r#"CREATE TABLE IF NOT EXISTS branch_protection_rules (
    id                 BIGSERIAL    PRIMARY KEY,
    org_id             BIGINT       NOT NULL DEFAULT 1,
    repo_id            BIGINT       NOT NULL REFERENCES repositories(id),
    branch             VARCHAR(255) NOT NULL,
    require_pr         BOOLEAN      NOT NULL DEFAULT FALSE,
    no_force_push      BOOLEAN      NOT NULL DEFAULT TRUE,
    no_delete          BOOLEAN      NOT NULL DEFAULT TRUE,
    required_approvals INTEGER      NOT NULL DEFAULT 0,
    created_at         TIMESTAMPTZ  NOT NULL,
    updated_at         TIMESTAMPTZ  NOT NULL,
    deleted_at         TIMESTAMPTZ
)"#,
    r#"CREATE UNIQUE INDEX IF NOT EXISTS branch_protection_repo_branch_uq
    ON branch_protection_rules(repo_id, branch) WHERE deleted_at IS NULL"#,
    // iter/15：PR 行内评论 resolve 标记（必须在 CREATE TABLE pr_comments 之后执行）
    "ALTER TABLE pr_comments ADD COLUMN IF NOT EXISTS resolved BOOLEAN NOT NULL DEFAULT FALSE",
    // iter/20：用户偏好（JSONB，键值对自由扩展）
    "ALTER TABLE users ADD COLUMN IF NOT EXISTS preferences JSONB NOT NULL DEFAULT '{}'",
    // ── iter/20 自定义角色权限 ──
    r#"CREATE TABLE IF NOT EXISTS role_definitions (
        id              BIGSERIAL    PRIMARY KEY,
        org_id          BIGINT       NOT NULL,
        name            VARCHAR(255) NOT NULL,
        description     TEXT         NOT NULL DEFAULT '',
        is_default      BOOLEAN      NOT NULL DEFAULT false,
        permissions     JSONB        NOT NULL DEFAULT '[]',
        created_at      TIMESTAMPTZ  NOT NULL,
        updated_at      TIMESTAMPTZ  NOT NULL,
        deleted_at      TIMESTAMPTZ
    )"#,
    r#"CREATE TABLE IF NOT EXISTS project_role_overrides (
        id                  BIGSERIAL    PRIMARY KEY,
        project_id          BIGINT       NOT NULL,
        role_definition_id  BIGINT       NOT NULL,
        permissions         JSONB        NOT NULL DEFAULT '[]',
        created_at          TIMESTAMPTZ  NOT NULL,
        updated_at          TIMESTAMPTZ  NOT NULL
    )"#,
    "ALTER TABLE project_members ADD COLUMN IF NOT EXISTS role_definition_id BIGINT",
    // 将默认角色名从英文 key 更新为中文显示名（修复 iter/20 早期 seed 的英文名问题）
    "UPDATE role_definitions SET name = '拥有者' WHERE name = 'owner' AND is_default = true",
    "UPDATE role_definitions SET name = '项目经理' WHERE name = 'pm' AND is_default = true",
    "UPDATE role_definitions SET name = '开发' WHERE name = 'dev' AND is_default = true",
    "UPDATE role_definitions SET name = '测试' WHERE name = 'qa' AND is_default = true",
    "UPDATE role_definitions SET name = '产品' WHERE name = 'po' AND is_default = true",
    "UPDATE role_definitions SET name = '访客' WHERE name = 'guest' AND is_default = true",
    // ── iter/20 组织扩展：slug + join_policy ──
    "ALTER TABLE organizations ADD COLUMN IF NOT EXISTS slug VARCHAR(255)",
    "ALTER TABLE organizations ADD COLUMN IF NOT EXISTS join_policy VARCHAR(32) NOT NULL DEFAULT 'invite'",
    "ALTER TABLE organizations ADD COLUMN IF NOT EXISTS description TEXT NOT NULL DEFAULT ''",
    "UPDATE organizations SET slug = 'worksy-official' WHERE slug IS NULL",
    // ── iter/20 组织成员表 ──
    r#"CREATE TABLE IF NOT EXISTS organization_members (
        id          BIGSERIAL    PRIMARY KEY,
        org_id      BIGINT       NOT NULL,
        user_id     BIGINT       NOT NULL,
        org_role    VARCHAR(32)  NOT NULL DEFAULT 'member',
        joined_at   TIMESTAMPTZ  NOT NULL,
        created_at  TIMESTAMPTZ  NOT NULL,
        updated_at  TIMESTAMPTZ  NOT NULL
    )"#,
    r#"CREATE UNIQUE INDEX IF NOT EXISTS org_members_org_user_uq
        ON organization_members(org_id, user_id)"#,
    // ── iter/20 组织邀请表 ──
    r#"CREATE TABLE IF NOT EXISTS organization_invites (
        id          BIGSERIAL    PRIMARY KEY,
        org_id      BIGINT       NOT NULL,
        code        VARCHAR(64)  NOT NULL,
        created_by  BIGINT       NOT NULL,
        expires_at  TIMESTAMPTZ,
        max_uses    INTEGER,
        use_count   INTEGER      NOT NULL DEFAULT 0,
        created_at  TIMESTAMPTZ  NOT NULL
    )"#,
    "CREATE UNIQUE INDEX IF NOT EXISTS org_invites_code_uq ON organization_invites(code)",
];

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
        // iter/15：PR 行内评论 resolve 标记 —— 移到 PR_MIGRATIONS 末尾（ALTER 在 CREATE TABLE 之后执行）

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
        // 注意：不要在此建 module 索引。iter/5 P10（见下文）已删 test_cases.module 列+该索引；
        // 若在此 CREATE INDEX ... ON test_cases(... module)，module 删除后再次启动会因引用已删列而崩
        // （"column module does not exist"）。索引本就随 module 一并退场，故此处留空。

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

        // ============ P8 iter/4 撤回 iter/1 + 加 review_status ============
        // 注意 FK 顺序：先删子表（reviews/revisions/links），再删主表（requirements）
        "DROP TABLE IF EXISTS requirement_story_links",
        "DROP TABLE IF EXISTS requirement_reviews",
        "DROP TABLE IF EXISTS requirement_revisions",
        "DROP TABLE IF EXISTS requirements",
        "DROP TABLE IF EXISTS wiki_pages",

        // 删 projects.next_requirement_seq 列
        "ALTER TABLE projects DROP COLUMN IF EXISTS next_requirement_seq",

        // work_items 加 review_status（pending / approved，NULL=未提交评审）
        "ALTER TABLE work_items ADD COLUMN IF NOT EXISTS review_status VARCHAR(16)",

        // ============ P9 iter/5 测试端做减法 + 用例评审 ============
        // 1) test_cases 加 review_status + story_id（先可空）
        "ALTER TABLE test_cases ADD COLUMN IF NOT EXISTS review_status VARCHAR(16)",
        "ALTER TABLE test_cases ADD COLUMN IF NOT EXISTS story_id BIGINT",

        // 2) backfill story_id：取 link 表第一条（仅在 link 表仍存在时执行——保证 P9 块二次启动安全）
        //    PostgreSQL parse 时若直接引用 test_case_story_links，删表后 backend 重启会爆 "relation does not exist"，
        //    所以包到 PL/pgSQL DO 块里走运行时查表存在性。
        r#"DO $$
           BEGIN
             IF to_regclass('public.test_case_story_links') IS NOT NULL THEN
               UPDATE test_cases tc SET story_id = (
                 SELECT work_item_id FROM test_case_story_links
                 WHERE test_case_id = tc.id LIMIT 1
               ) WHERE tc.story_id IS NULL;
             END IF;
           END $$"#,

        // 3) 先 DROP test_runs + link 表（它们对 test_cases 有 FK，挡住后续 DELETE 孤儿用例）
        "DROP TABLE IF EXISTS test_runs",
        "DROP TABLE IF EXISTS test_case_story_links",

        // 4) 没挂 Story 的孤儿用例清除（demo seed 可重建）
        "DELETE FROM test_cases WHERE story_id IS NULL",

        // 5) story_id NOT NULL + 索引
        "ALTER TABLE test_cases ALTER COLUMN story_id SET NOT NULL",
        "CREATE INDEX IF NOT EXISTS test_cases_story_id_idx ON test_cases(story_id)",

        // 6) work_items 加 origin_test_case_id + 部分索引
        "ALTER TABLE work_items ADD COLUMN IF NOT EXISTS origin_test_case_id BIGINT",
        "CREATE INDEX IF NOT EXISTS work_items_origin_tc_idx ON work_items(origin_test_case_id) WHERE origin_test_case_id IS NOT NULL",

        // ============ P10 iter/5 polish: 删 test_cases.module ============
        // module 在 iter/5 引入 Story 1:N 必填后语义重叠（Story 已是第一层分组），做减法
        "DROP INDEX IF EXISTS test_cases_project_module_idx",
        "ALTER TABLE test_cases DROP COLUMN IF EXISTS module",

        // ============ iter/6 Excalidraw 画板移植 ============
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

        // ============ 内置 OpenPencil 设计稿 ============
        "ALTER TABLE projects ADD COLUMN IF NOT EXISTS next_design_seq BIGINT NOT NULL DEFAULT 1",

        r#"CREATE TABLE IF NOT EXISTS designs (
            id              BIGSERIAL PRIMARY KEY,
            org_id          BIGINT       NOT NULL DEFAULT 1,
            project_id      BIGINT       NOT NULL REFERENCES projects(id),
            key             VARCHAR(64)  NOT NULL UNIQUE,
            title           VARCHAR(255) NOT NULL DEFAULT '未命名设计',
            content_json    JSONB        NOT NULL DEFAULT '{}'::jsonb,
            thumbnail_path  VARCHAR(255),
            author_id       BIGINT       NOT NULL REFERENCES users(id),
            created_at      TIMESTAMPTZ  NOT NULL,
            updated_at      TIMESTAMPTZ  NOT NULL,
            deleted_at      TIMESTAMPTZ
        )"#,
        "CREATE INDEX IF NOT EXISTS designs_project_idx ON designs(project_id) WHERE deleted_at IS NULL",
        "CREATE INDEX IF NOT EXISTS designs_author_idx ON designs(author_id)",

        // ============ iter/7 内置 git server（M1：2 表）============
        r#"CREATE TABLE IF NOT EXISTS repositories (
            id              BIGSERIAL    PRIMARY KEY,
            org_id          BIGINT       NOT NULL DEFAULT 1,
            project_id      BIGINT       NOT NULL REFERENCES projects(id),
            slug            VARCHAR(64)  NOT NULL,
            name            VARCHAR(255) NOT NULL,
            description     TEXT,
            default_branch  VARCHAR(255) NOT NULL DEFAULT 'main',
            disk_path       VARCHAR(512) NOT NULL,
            next_pr_number  BIGINT       NOT NULL DEFAULT 1,
            created_by      BIGINT       NOT NULL REFERENCES users(id),
            created_at      TIMESTAMPTZ  NOT NULL,
            updated_at      TIMESTAMPTZ  NOT NULL,
            deleted_at      TIMESTAMPTZ
        )"#,
        "CREATE UNIQUE INDEX IF NOT EXISTS repositories_project_slug_uq ON repositories(project_id, slug) WHERE deleted_at IS NULL",
        "CREATE INDEX IF NOT EXISTS repositories_project_idx ON repositories(project_id) WHERE deleted_at IS NULL",
        r#"CREATE TABLE IF NOT EXISTS git_access_tokens (
            id            BIGSERIAL    PRIMARY KEY,
            org_id        BIGINT       NOT NULL DEFAULT 1,
            user_id       BIGINT       NOT NULL REFERENCES users(id),
            name          VARCHAR(255) NOT NULL,
            token_hash    VARCHAR(255) NOT NULL,
            token_prefix  VARCHAR(32)  NOT NULL,
            last_used_at  TIMESTAMPTZ,
            expires_at    TIMESTAMPTZ,
            created_at    TIMESTAMPTZ  NOT NULL,
            updated_at    TIMESTAMPTZ  NOT NULL,
            deleted_at    TIMESTAMPTZ
        )"#,
        "CREATE INDEX IF NOT EXISTS git_access_tokens_user_idx ON git_access_tokens(user_id) WHERE deleted_at IS NULL",
        "CREATE INDEX IF NOT EXISTS git_access_tokens_prefix_idx ON git_access_tokens(token_prefix) WHERE deleted_at IS NULL",

        // ============ iter/7 内置 git server（M3 commit↔工作项关联） ============
        r#"CREATE TABLE IF NOT EXISTS commit_links (
            id            BIGSERIAL    PRIMARY KEY,
            org_id        BIGINT       NOT NULL DEFAULT 1,
            repo_id       BIGINT       NOT NULL REFERENCES repositories(id),
            commit_sha    VARCHAR(64)  NOT NULL,
            work_item_id  BIGINT       NOT NULL REFERENCES work_items(id),
            created_at    TIMESTAMPTZ  NOT NULL
        )"#,
        "CREATE UNIQUE INDEX IF NOT EXISTS commit_links_uq ON commit_links(repo_id, commit_sha, work_item_id)",
        "CREATE INDEX IF NOT EXISTS commit_links_work_item_idx ON commit_links(work_item_id)",
        "CREATE INDEX IF NOT EXISTS commit_links_repo_sha_idx ON commit_links(repo_id, commit_sha)",
        // ============ iter/9 LLM 供应商对齐 amis-ai ============
        "ALTER TABLE llm_providers ADD COLUMN IF NOT EXISTS preferred_model TEXT",
        // 槽位语义：同 task_type 多条 active 只留最新一条（id 最大），其余停用
        r#"UPDATE model_configs SET is_active = false, updated_at = NOW()
           WHERE is_active AND deleted_at IS NULL
             AND id NOT IN (
               SELECT MAX(id) FROM model_configs
               WHERE is_active AND deleted_at IS NULL
               GROUP BY org_id, task_type
             )"#,
        // 每个 task_type 最多 1 条激活（对齐 amis-ai 的 partial unique index 兜底）
        r#"CREATE UNIQUE INDEX IF NOT EXISTS model_configs_active_task_uq
           ON model_configs(org_id, task_type)
           WHERE is_active AND deleted_at IS NULL"#,
        // ============ iter/10 系统参数（AI 限流等全局配置） ============
        "CREATE UNIQUE INDEX IF NOT EXISTS system_settings_org_key_uq ON system_settings(org_id, key)",

        // ============ iter/17 便利补全：Release + 仓库 watch ============
        // 发布（挂在 git tag 之上，产物附件复用 attachments target_type='release'）
        r#"CREATE TABLE IF NOT EXISTS releases (
            id             BIGSERIAL    PRIMARY KEY,
            org_id         BIGINT       NOT NULL DEFAULT 1,
            repo_id        BIGINT       NOT NULL REFERENCES repositories(id),
            tag_name       VARCHAR(255) NOT NULL,
            name           VARCHAR(255) NOT NULL,
            body           TEXT,
            is_prerelease  BOOLEAN      NOT NULL DEFAULT FALSE,
            created_by     BIGINT       NOT NULL REFERENCES users(id),
            created_at     TIMESTAMPTZ  NOT NULL,
            updated_at     TIMESTAMPTZ  NOT NULL,
            deleted_at     TIMESTAMPTZ
        )"#,
        "CREATE UNIQUE INDEX IF NOT EXISTS releases_repo_tag_uq ON releases(repo_id, tag_name) WHERE deleted_at IS NULL",
        "CREATE INDEX IF NOT EXISTS releases_repo_time_idx ON releases(repo_id, created_at DESC) WHERE deleted_at IS NULL",
        // 仓库订阅（watch 整仓动态）
        r#"CREATE TABLE IF NOT EXISTS repo_watchers (
            repo_id     BIGINT      NOT NULL REFERENCES repositories(id),
            user_id     BIGINT      NOT NULL REFERENCES users(id),
            org_id      BIGINT      NOT NULL DEFAULT 1,
            created_at  TIMESTAMPTZ NOT NULL,
            PRIMARY KEY (repo_id, user_id)
        )"#,
        "CREATE INDEX IF NOT EXISTS repo_watchers_repo_idx ON repo_watchers(repo_id)",
        "CREATE INDEX IF NOT EXISTS repo_watchers_user_idx ON repo_watchers(user_id)",

        // ============ iter/18 文档资料库：文件节点（kind='file' + attachment_id 1:1 关联物理文件） ============
        "ALTER TABLE documents ADD COLUMN IF NOT EXISTS attachment_id BIGINT",

        // ============ iter/19 统一 @ 引用系统：引用边索引 ============
        r#"CREATE TABLE IF NOT EXISTS entity_references (
            id           BIGSERIAL    PRIMARY KEY,
            org_id       BIGINT       NOT NULL DEFAULT 1,
            project_id   BIGINT       NOT NULL REFERENCES projects(id),
            source_type  VARCHAR(32)  NOT NULL,
            source_id    BIGINT       NOT NULL,
            target_type  VARCHAR(32)  NOT NULL,
            target_id    BIGINT       NOT NULL,
            target_ref   TEXT,
            target_path  TEXT,
            created_at   TIMESTAMPTZ  NOT NULL,
            updated_at   TIMESTAMPTZ  NOT NULL,
            deleted_at   TIMESTAMPTZ
        )"#,
        // 反链查询：谁引用了我
        "CREATE INDEX IF NOT EXISTS entity_refs_target_idx ON entity_references(target_type, target_id) WHERE deleted_at IS NULL",
        // 重建某 source 的引用集合（先删后插用）
        "CREATE INDEX IF NOT EXISTS entity_refs_source_idx ON entity_references(source_type, source_id) WHERE deleted_at IS NULL",
        "CREATE INDEX IF NOT EXISTS entity_refs_project_idx ON entity_references(project_id) WHERE deleted_at IS NULL",
        // ——————————————————————————————
        // iter/21：AI 对话（ai_conversations + ai_messages）
        // 基础表由 create_table_from_entity 创建，迁移只补 FK + 索引
        // ——————————————————————————————
        "CREATE INDEX IF NOT EXISTS ai_convs_user_idx ON ai_conversations(user_id) WHERE deleted_at IS NULL",
        "CREATE INDEX IF NOT EXISTS ai_convs_org_idx ON ai_conversations(org_id) WHERE deleted_at IS NULL",
        "CREATE INDEX IF NOT EXISTS ai_msgs_conv_idx ON ai_messages(conversation_id)",
        "CREATE INDEX IF NOT EXISTS ai_msgs_org_idx ON ai_messages(org_id)",
        // 消息恒按会话+时间取，缺复合索引时长会话要扫全表再排序
        "CREATE INDEX IF NOT EXISTS ai_msgs_conv_time_idx ON ai_messages(conversation_id, created_at)",
        // ——————————————————————————————
        // iter/22：AI 会话可绑定项目（绑定后才能 @ 引用该项目实体作上下文）
        // ——————————————————————————————
        "ALTER TABLE ai_conversations ADD COLUMN IF NOT EXISTS project_id BIGINT",
        "CREATE INDEX IF NOT EXISTS ai_convs_project_idx ON ai_conversations(project_id) WHERE deleted_at IS NULL",
    ];

    for sql in migrations.iter().chain(PR_MIGRATIONS.iter()) {
        let stmt = Statement::from_string(backend, sql.to_string());
        db.execute(stmt).await?;
    }

    tracing::info!(
        "schema migrations applied ({} statements)",
        migrations.len() + PR_MIGRATIONS.len()
    );
    Ok(())
}

/// 种子数据：保证至少有一个默认组织（id=1）。
pub async fn seed_initial(db: &DatabaseConnection) -> anyhow::Result<()> {
    let count = organization::Entity::find().count(db).await?;
    if count == 0 {
        let now = time::now();
        let org = organization::ActiveModel {
            name: Set("默认组织".to_string()),
            slug: Set("worksy-official".to_string()),
            join_policy: Set("invite".to_string()),
            created_at: Set(now),
            updated_at: Set(now),
            ..Default::default()
        };
        org.insert(db).await?;
        tracing::info!("已初始化默认组织 (id=1)");
    }
    Ok(())
}

/// 种子默认角色模板（仅当 role_definitions 为空时才插入，幂等）。
pub async fn seed_default_roles(db: &DatabaseConnection) -> anyhow::Result<()> {
    use sea_orm::{ColumnTrait, QueryFilter};

    let org_id: i64 = 1;

    let count = role_definition::Entity::find()
        .filter(role_definition::Column::OrgId.eq(org_id))
        .count(db)
        .await?;

    if count == 0 {
        use role_definition::{default_permissions, DEFAULT_ROLES};

        for (name, display) in DEFAULT_ROLES {
            let perms = default_permissions(name);
            let model = role_definition::ActiveModel {
                org_id: Set(org_id),
                name: Set(display.to_string()),
                description: Set(String::new()),
                is_default: Set(true),
                permissions: Set(serde_json::json!(perms)),
                created_at: Set(time::now()),
                updated_at: Set(time::now()),
                ..Default::default()
            };
            model.insert(db).await?;
        }
        tracing::info!("已种子 6 个默认角色定义 (org_id={})", org_id);
    }
    Ok(())
}

/// 种子组织成员：把默认组织 name/slug 更新为正式名称，并为所有现有用户创建
/// organization_members 记录（boss → org_admin，其余 → member）。幂等。
pub async fn seed_organization_members(db: &DatabaseConnection) -> anyhow::Result<()> {
    use sea_orm::{ColumnTrait, QueryFilter, Set};

    let org_id: i64 = 1;
    let now = time::now();

    // 1) 更新默认组织 name / slug（幂等）
    let org = organization::Entity::find_by_id(org_id).one(db).await?;
    if let Some(org) = org {
        let mut active: organization::ActiveModel = org.into();
        active.name = Set("Worksy 官方".to_string());
        active.slug = Set("worksy-official".to_string());
        active.updated_at = Set(now);
        active.update(db).await?;
        tracing::info!("默认组织已更新为 Worksy 官方 (slug=worksy-official)");
    }

    // 2) 为所有现有用户补 organization_members 记录（幂等）
    let users = user::Entity::find()
        .filter(user::Column::DeletedAt.is_null())
        .all(db)
        .await?;

    for u in &users {
        // 已存在则跳过
        let exists = organization_member::Entity::find()
            .filter(organization_member::Column::OrgId.eq(org_id))
            .filter(organization_member::Column::UserId.eq(u.id))
            .count(db)
            .await?;
        if exists > 0 {
            continue;
        }

        let role = if u.username == "boss" {
            organization_member::ORG_ROLE_ADMIN
        } else {
            organization_member::ORG_ROLE_MEMBER
        };

        let member = organization_member::ActiveModel {
            org_id: Set(org_id),
            user_id: Set(u.id),
            org_role: Set(role.to_string()),
            joined_at: Set(u.created_at),
            created_at: Set(now),
            updated_at: Set(now),
            ..Default::default()
        };
        member.insert(db).await?;
    }

    tracing::info!(
        "已为 {} 位用户创建 organization_members 记录",
        users.len()
    );
    Ok(())
}

/// 种子 AI 供应商（Agnes AI）+ 三个模型配置槽位（ai_chat / ai_image / ai_video）。
/// 仅在组织内尚无任何供应商时插入，幂等。
pub async fn seed_ai_providers(db: &DatabaseConnection) -> anyhow::Result<()> {
    use sea_orm::{ColumnTrait, EntityTrait, PaginatorTrait, QueryFilter, Set};

    let org_id: i64 = 1;
    let now = time::now();

    // 已有供应商则跳过
    let count = llm_provider::Entity::find()
        .filter(llm_provider::Column::OrgId.eq(org_id))
        .filter(llm_provider::Column::DeletedAt.is_null())
        .count(db)
        .await?;
    if count > 0 {
        tracing::info!("已有 {} 个 LLM 供应商，跳过 AI 种子", count);
        return Ok(());
    }

    // ——— 插入 Agnes AI 供应商（api_key 为占位符，部署后请在管理后台「系统设置 → LLM 供应商」改为真实 key）———
    let provider = llm_provider::ActiveModel {
        org_id: Set(org_id),
        name: Set("Agnes AI".to_string()),
        base_url: Set("https://apihub.agnes-ai.com/v1".to_string()),
        api_key: Set("sk-xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx".to_string()),
        protocol: Set("openai".to_string()),
        preferred_model: Set(Some("agnes-2.0-flash".to_string())),
        is_active: Set(true),
        created_at: Set(now),
        updated_at: Set(now),
        deleted_at: Set(None),
        ..Default::default()
    };
    let prov = provider.insert(db).await?;
    let provider_id = prov.id;
    tracing::info!(
        "已种子 Agnes AI 供应商 (id={}, base_url=https://apihub.agnes-ai.com/v1)",
        provider_id
    );

    // ——— 插入 3 个模型配置 ———
    let configs: Vec<(&str, &str, f32, Option<i32>)> = vec![
        ("ai_chat", "agnes-2.0-flash", 0.7, Some(4096)),
        ("ai_image", "agnes-image-2.1-flash", 0.0, None),
        ("ai_video", "agnes-video-v2.0", 0.0, None),
    ];

    for (task_type, model_name, temperature, max_tokens) in configs {
        let cfg = model_config::ActiveModel {
            org_id: Set(org_id),
            task_type: Set(task_type.to_string()),
            provider_id: Set(provider_id),
            model_name: Set(model_name.to_string()),
            temperature: Set(temperature),
            max_tokens: Set(max_tokens),
            is_active: Set(true),
            created_at: Set(now),
            updated_at: Set(now),
            deleted_at: Set(None),
            ..Default::default()
        };
        cfg.insert(db).await?;
        tracing::info!("已种子模型配置 task_type={} model={}", task_type, model_name);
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
    let design_thumb_dir = std::path::PathBuf::from(upload_dir).join("design-thumbnails");
    std::fs::create_dir_all(&design_thumb_dir)?;
    // git 裸仓库根目录（与 storage/uploads 同卷管理）。
    // upload_dir 形如 "./storage/uploads"，其父目录下建 "repos"。
    let repos_root = Path::new(upload_dir)
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("repos");
    std::fs::create_dir_all(&repos_root)?;
    tracing::info!("已确认 git 仓库目录 {}", repos_root.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::PR_MIGRATIONS;

    #[test]
    fn pr_tables_present_in_migrations() {
        let all = PR_MIGRATIONS.join("\n");
        assert!(all.contains("CREATE TABLE IF NOT EXISTS pull_requests"));
        assert!(all.contains("CREATE TABLE IF NOT EXISTS pr_reviews"));
        assert!(all.contains("CREATE TABLE IF NOT EXISTS pr_comments"));
        assert!(all.contains("pull_requests_repo_number_uq"));
        assert!(all.contains("CREATE TABLE IF NOT EXISTS organization_members"));
        assert!(all.contains("CREATE TABLE IF NOT EXISTS organization_invites"));
        assert!(all.contains("org_members_org_user_uq"));
        assert!(all.contains("org_invites_code_uq"));
    }
}
