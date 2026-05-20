use std::sync::Arc;

use sea_orm::DatabaseConnection;

use crate::{config::Config, services::notify::NotifyDispatcher};

#[derive(Clone)]
pub struct AppState {
    pub db: DatabaseConnection,
    pub config: Arc<Config>,
    pub notifier: Arc<NotifyDispatcher>,
}

impl AppState {
    pub fn new(db: DatabaseConnection, config: Config, notifier: Arc<NotifyDispatcher>) -> Self {
        Self {
            db,
            config: Arc::new(config),
            notifier,
        }
    }
}
