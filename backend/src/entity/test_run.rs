use chrono::{DateTime, FixedOffset};
use sea_orm::entity::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Serialize, Deserialize)]
#[sea_orm(table_name = "test_runs")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i64,
    pub org_id: i64,
    pub project_id: i64,
    pub test_case_id: i64,
    pub iteration_id: Option<i64>,
    /// "pass" | "fail" | "blocked" | "skip"
    pub result: String,
    pub runner_id: i64,
    pub executed_at: DateTime<FixedOffset>,
    pub duration_ms: Option<i32>,
    #[sea_orm(column_type = "Text", nullable)]
    pub note: Option<String>,
    pub bug_id: Option<i64>,
    pub created_at: DateTime<FixedOffset>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}
impl ActiveModelBehavior for ActiveModel {}

pub const RESULT_PASS: &str = "pass";
pub const RESULT_FAIL: &str = "fail";
pub const RESULT_BLOCKED: &str = "blocked";
pub const RESULT_SKIP: &str = "skip";
pub const ALL_RESULTS: &[&str] = &[RESULT_PASS, RESULT_FAIL, RESULT_BLOCKED, RESULT_SKIP];

pub fn is_valid_result(r: &str) -> bool {
    ALL_RESULTS.contains(&r)
}
