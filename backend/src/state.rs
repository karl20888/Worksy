use std::sync::Arc;

use sea_orm::DatabaseConnection;

use crate::{
    config::Config, services::notify::NotifyDispatcher, services::rate_limit::AiRateWindows,
};

#[derive(Clone)]
pub struct AppState {
    pub db: DatabaseConnection,
    pub config: Arc<Config>,
    pub notifier: Arc<NotifyDispatcher>,
    /// AI 接口每用户滑动窗口限流（进程内存态）
    pub ai_rate: Arc<AiRateWindows>,
}

impl AppState {
    pub fn new(db: DatabaseConnection, config: Config, notifier: Arc<NotifyDispatcher>) -> Self {
        Self {
            db,
            config: Arc::new(config),
            notifier,
            ai_rate: Arc::new(AiRateWindows::default()),
        }
    }
}
