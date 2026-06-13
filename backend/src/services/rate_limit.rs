//! AI 接口限流：每用户 60s 滑动窗口，上限读 system_settings.ai_rate_limit_per_minute。
//! 0 或未配置 = 不限流（内部使用的默认姿势）；窗口在进程内存，重启清零可接受。

use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use sea_orm::{ColumnTrait, EntityTrait, QueryFilter};

use crate::entity::system_setting;
use crate::error::ApiError;
use crate::state::AppState;

/// 每用户请求时间戳滑动窗口。
#[derive(Default)]
pub struct AiRateWindows(Mutex<HashMap<i64, VecDeque<Instant>>>);

impl AiRateWindows {
    /// 纯窗口判定：limit<=0 恒放行；放行时记录本次时间戳。
    /// now 由调用方传入，便于单测推演时间。
    fn check(&self, user_id: i64, limit: i64, now: Instant) -> bool {
        if limit <= 0 {
            return true;
        }
        let mut map = self.0.lock().unwrap();
        let q = map.entry(user_id).or_default();
        let cutoff = now - Duration::from_secs(60);
        while q.front().is_some_and(|t| *t < cutoff) {
            q.pop_front();
        }
        if (q.len() as i64) >= limit {
            return false;
        }
        q.push_back(now);
        true
    }
}

/// AI 调用前置检查：读配置 → 滑动窗口判定 → 超限 429。
pub async fn ensure_ai_rate(state: &AppState, org_id: i64, user_id: i64) -> Result<(), ApiError> {
    let limit = system_setting::Entity::find()
        .filter(system_setting::Column::OrgId.eq(org_id))
        .filter(system_setting::Column::Key.eq(system_setting::KEY_AI_RATE_LIMIT_PER_MINUTE))
        .one(&state.db)
        .await?
        .and_then(|s| s.value.as_i64())
        .unwrap_or(0); // 默认不限流
    if state.ai_rate.check(user_id, limit, Instant::now()) {
        Ok(())
    } else {
        Err(ApiError::TooManyRequests(format!(
            "AI 调用太频繁：每用户每分钟最多 {limit} 次，请稍后再试"
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero_limit_always_allows() {
        let w = AiRateWindows::default();
        let now = Instant::now();
        for _ in 0..100 {
            assert!(w.check(1, 0, now));
        }
        // 负数同样视为不限流
        assert!(w.check(1, -1, now));
    }

    #[test]
    fn over_limit_rejected_then_window_slides() {
        let w = AiRateWindows::default();
        let t0 = Instant::now();
        assert!(w.check(7, 2, t0));
        assert!(w.check(7, 2, t0 + Duration::from_secs(1)));
        // 第 3 次（窗口内）拒绝
        assert!(!w.check(7, 2, t0 + Duration::from_secs(2)));
        // 61s 后最早一条滑出窗口 → 放行
        assert!(w.check(7, 2, t0 + Duration::from_secs(61)));
        // 用户隔离：别的用户不受影响
        assert!(w.check(8, 2, t0 + Duration::from_secs(2)));
    }
}
