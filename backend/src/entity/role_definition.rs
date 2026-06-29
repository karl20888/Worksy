use chrono::{DateTime, FixedOffset};
use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Serialize, Deserialize)]
#[sea_orm(table_name = "role_definitions")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i64,

    pub org_id: i64,

    pub name: String,

    pub description: String,

    pub is_default: bool,

    pub permissions: serde_json::Value,

    pub created_at: DateTime<FixedOffset>,

    pub updated_at: DateTime<FixedOffset>,

    pub deleted_at: Option<DateTime<FixedOffset>>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}

// ── 角色名称常量（权威定义，与 project_member.rs 中的向后兼容常量保持一致）──

pub const ROLE_OWNER: &str = "owner";
pub const ROLE_PM: &str = "pm";
pub const ROLE_DEV: &str = "dev";
pub const ROLE_QA: &str = "qa";
pub const ROLE_PO: &str = "po";
pub const ROLE_GUEST: &str = "guest";

pub const DEFAULT_ROLES: &[(&str, &str)] = &[
    (ROLE_OWNER, "拥有者"),
    (ROLE_PM, "项目经理"),
    (ROLE_DEV, "开发"),
    (ROLE_QA, "测试"),
    (ROLE_PO, "产品"),
    (ROLE_GUEST, "访客"),
];

// ── 权限点常量（10 组，35+ 权限点）──

pub mod perms {
    // 项目管理
    pub const PROJECT_EDIT: &str = "project.edit";
    pub const PROJECT_ARCHIVE: &str = "project.archive";
    pub const PROJECT_MANAGE_MEMBERS: &str = "project.manage_members";
    pub const PROJECT_MANAGE_ROLES: &str = "project.manage_roles";

    // 工作项
    pub const WORK_ITEM_CREATE_STORY: &str = "work_item.create_story";
    pub const WORK_ITEM_CREATE_TASK: &str = "work_item.create_task";
    pub const WORK_ITEM_CREATE_BUG: &str = "work_item.create_bug";
    pub const WORK_ITEM_EDIT: &str = "work_item.edit";
    pub const WORK_ITEM_DELETE: &str = "work_item.delete";
    pub const WORK_ITEM_TRANSITION: &str = "work_item.transition";
    pub const WORK_ITEM_REVIEW: &str = "work_item.review";

    // 迭代
    pub const ITERATION_CREATE: &str = "iteration.create";
    pub const ITERATION_EDIT: &str = "iteration.edit";
    pub const ITERATION_DELETE: &str = "iteration.delete";

    // 文档
    pub const DOCUMENT_CREATE: &str = "document.create";
    pub const DOCUMENT_EDIT: &str = "document.edit";
    pub const DOCUMENT_DELETE: &str = "document.delete";
    pub const DOCUMENT_MANAGE: &str = "document.manage";

    // 测试用例
    pub const TEST_CASE_CREATE: &str = "test_case.create";
    pub const TEST_CASE_EDIT: &str = "test_case.edit";
    pub const TEST_CASE_DELETE: &str = "test_case.delete";
    pub const TEST_CASE_REVIEW: &str = "test_case.review";

    // 画板
    pub const DRAWING_CREATE: &str = "drawing.create";
    pub const DRAWING_EDIT: &str = "drawing.edit";
    pub const DRAWING_DELETE: &str = "drawing.delete";

    // 设计
    pub const DESIGN_CREATE: &str = "design.create";
    pub const DESIGN_EDIT: &str = "design.edit";
    pub const DESIGN_DELETE: &str = "design.delete";
    pub const DESIGN_AI_ACCESS: &str = "design.ai_access";

    // 代码
    pub const REPO_CREATE: &str = "repo.create";
    pub const REPO_MANAGE: &str = "repo.manage";
    pub const REPO_PUSH: &str = "repo.push";
    pub const REPO_CREATE_PR: &str = "repo.create_pr";
    pub const REPO_REVIEW_PR: &str = "repo.review_pr";
    pub const REPO_MERGE_PR: &str = "repo.merge_pr";
    pub const REPO_MANAGE_BRANCHES: &str = "repo.manage_branches";
    pub const REPO_CREATE_RELEASE: &str = "repo.create_release";

    // 评论
    pub const COMMENT_CREATE: &str = "comment.create";
    pub const COMMENT_MANAGE: &str = "comment.manage";

    // 附件
    pub const ATTACHMENT_UPLOAD: &str = "attachment.upload";
    pub const ATTACHMENT_DELETE: &str = "attachment.delete";

    /// 所有权限点 key → 中文说明（用于管理界面展示）
    pub fn all() -> Vec<(&'static str, &'static str)> {
        vec![
            // 项目管理
            (PROJECT_EDIT, "编辑项目"),
            (PROJECT_ARCHIVE, "归档项目"),
            (PROJECT_MANAGE_MEMBERS, "管理成员"),
            (PROJECT_MANAGE_ROLES, "管理角色"),
            // 工作项
            (WORK_ITEM_CREATE_STORY, "创建需求"),
            (WORK_ITEM_CREATE_TASK, "创建任务"),
            (WORK_ITEM_CREATE_BUG, "创建缺陷"),
            (WORK_ITEM_EDIT, "编辑工作项"),
            (WORK_ITEM_DELETE, "删除工作项"),
            (WORK_ITEM_TRANSITION, "流转状态"),
            (WORK_ITEM_REVIEW, "评审工作项"),
            // 迭代
            (ITERATION_CREATE, "创建迭代"),
            (ITERATION_EDIT, "编辑迭代"),
            (ITERATION_DELETE, "删除迭代"),
            // 文档
            (DOCUMENT_CREATE, "创建文档"),
            (DOCUMENT_EDIT, "编辑文档"),
            (DOCUMENT_DELETE, "删除文档"),
            (DOCUMENT_MANAGE, "管理文档库"),
            // 测试用例
            (TEST_CASE_CREATE, "创建测试用例"),
            (TEST_CASE_EDIT, "编辑测试用例"),
            (TEST_CASE_DELETE, "删除测试用例"),
            (TEST_CASE_REVIEW, "评审测试用例"),
            // 画板
            (DRAWING_CREATE, "创建画板"),
            (DRAWING_EDIT, "编辑画板"),
            (DRAWING_DELETE, "删除画板"),
            // 设计
            (DESIGN_CREATE, "创建设计"),
            (DESIGN_EDIT, "编辑设计"),
            (DESIGN_DELETE, "删除设计"),
            (DESIGN_AI_ACCESS, "AI 设计"),
            // 代码
            (REPO_CREATE, "创建仓库"),
            (REPO_MANAGE, "管理仓库"),
            (REPO_PUSH, "推送代码"),
            (REPO_CREATE_PR, "创建 PR"),
            (REPO_REVIEW_PR, "评审 PR"),
            (REPO_MERGE_PR, "合并 PR"),
            (REPO_MANAGE_BRANCHES, "管理分支保护"),
            (REPO_CREATE_RELEASE, "发布版本"),
            // 评论
            (COMMENT_CREATE, "发表评论"),
            (COMMENT_MANAGE, "管理评论"),
            // 附件
            (ATTACHMENT_UPLOAD, "上传附件"),
            (ATTACHMENT_DELETE, "删除附件"),
        ]
    }

    /// 按角色名返回默认权限点列表
    pub fn default_for(role: &str) -> &'static [&'static str] {
        super::default_permissions(role)
    }
}

/// 默认角色权限映射（拥有者/项目经理/开发/测试/产品/访客）
pub fn default_permissions(role: &str) -> &'static [&'static str] {
    use perms::*;
    match role {
        ROLE_OWNER => &[
            PROJECT_EDIT,
            PROJECT_ARCHIVE,
            PROJECT_MANAGE_MEMBERS,
            PROJECT_MANAGE_ROLES,
            WORK_ITEM_CREATE_STORY,
            WORK_ITEM_CREATE_TASK,
            WORK_ITEM_CREATE_BUG,
            WORK_ITEM_EDIT,
            WORK_ITEM_DELETE,
            WORK_ITEM_TRANSITION,
            WORK_ITEM_REVIEW,
            ITERATION_CREATE,
            ITERATION_EDIT,
            ITERATION_DELETE,
            DOCUMENT_CREATE,
            DOCUMENT_EDIT,
            DOCUMENT_DELETE,
            DOCUMENT_MANAGE,
            TEST_CASE_CREATE,
            TEST_CASE_EDIT,
            TEST_CASE_DELETE,
            TEST_CASE_REVIEW,
            DRAWING_CREATE,
            DRAWING_EDIT,
            DRAWING_DELETE,
            DESIGN_CREATE,
            DESIGN_EDIT,
            DESIGN_DELETE,
            DESIGN_AI_ACCESS,
            REPO_CREATE,
            REPO_MANAGE,
            REPO_PUSH,
            REPO_CREATE_PR,
            REPO_REVIEW_PR,
            REPO_MERGE_PR,
            REPO_MANAGE_BRANCHES,
            REPO_CREATE_RELEASE,
            COMMENT_CREATE,
            COMMENT_MANAGE,
            ATTACHMENT_UPLOAD,
            ATTACHMENT_DELETE,
        ],
        ROLE_PM => &[
            PROJECT_EDIT,
            PROJECT_MANAGE_MEMBERS,
            PROJECT_MANAGE_ROLES,
            WORK_ITEM_CREATE_STORY,
            WORK_ITEM_CREATE_TASK,
            WORK_ITEM_CREATE_BUG,
            WORK_ITEM_EDIT,
            WORK_ITEM_DELETE,
            WORK_ITEM_TRANSITION,
            WORK_ITEM_REVIEW,
            ITERATION_CREATE,
            ITERATION_EDIT,
            ITERATION_DELETE,
            DOCUMENT_CREATE,
            DOCUMENT_EDIT,
            DOCUMENT_DELETE,
            DOCUMENT_MANAGE,
            TEST_CASE_CREATE,
            TEST_CASE_EDIT,
            TEST_CASE_DELETE,
            TEST_CASE_REVIEW,
            DRAWING_CREATE,
            DRAWING_EDIT,
            DRAWING_DELETE,
            DESIGN_CREATE,
            DESIGN_EDIT,
            DESIGN_DELETE,
            DESIGN_AI_ACCESS,
            REPO_CREATE,
            REPO_MANAGE,
            REPO_CREATE_PR,
            REPO_REVIEW_PR,
            REPO_MERGE_PR,
            REPO_MANAGE_BRANCHES,
            REPO_CREATE_RELEASE,
            COMMENT_CREATE,
            COMMENT_MANAGE,
            ATTACHMENT_UPLOAD,
            ATTACHMENT_DELETE,
        ],
        ROLE_DEV => &[
            WORK_ITEM_CREATE_TASK,
            WORK_ITEM_CREATE_BUG,
            WORK_ITEM_EDIT,
            WORK_ITEM_TRANSITION,
            DOCUMENT_CREATE,
            DOCUMENT_EDIT,
            REPO_CREATE,
            REPO_PUSH,
            REPO_CREATE_PR,
            COMMENT_CREATE,
            ATTACHMENT_UPLOAD,
        ],
        ROLE_QA => &[
            WORK_ITEM_CREATE_BUG,
            WORK_ITEM_EDIT,
            WORK_ITEM_TRANSITION,
            TEST_CASE_CREATE,
            TEST_CASE_EDIT,
            TEST_CASE_DELETE,
            TEST_CASE_REVIEW,
            COMMENT_CREATE,
            ATTACHMENT_UPLOAD,
        ],
        ROLE_PO => &[
            WORK_ITEM_CREATE_STORY,
            WORK_ITEM_EDIT,
            DOCUMENT_CREATE,
            DOCUMENT_EDIT,
            REPO_REVIEW_PR,
            COMMENT_CREATE,
            ATTACHMENT_UPLOAD,
        ],
        ROLE_GUEST => &[COMMENT_CREATE],
        _ => &[],
    }
}
