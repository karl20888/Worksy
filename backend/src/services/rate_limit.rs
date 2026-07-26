//! AI 接口限流：每用户 60s 滑动窗口，上限读 system_settings.ai_rate_limit_per_minute。
//! 0 或未配置 = 不限流（内部使用的默认姿势）；窗口在进程内存，重启清零可接受。

use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use sea_orm::{ColumnTrait, EntityTrait, QueryFilter};

use crate::entity::system_setting;
use crate::error::ApiError;
use crate::state::AppState;

/// 未配置时的兜底上限。此前默认 0（不限流）且 seed 从不写这个键，
/// 等于开箱裸奔——任何拿到账号的人都能无限刷付费 LLM。
/// 显式配 0 仍表示"不限流"，这是管理后台既有的产品语义。
pub const DEFAULT_AI_RATE_PER_MIN: i64 = 30;

/// 决定实际生效的上限：区分"没配过"与"显式配了 0"。
fn resolve_limit(configured: Option<i64>) -> i64 {
    configured.unwrap_or(DEFAULT_AI_RATE_PER_MIN)
}

/// 每用户请求时间戳滑动窗口。
#[derive(Default)]
pub struct AiRateWindows(Mutex<HashMap<i64, VecDeque<Instant>>>);

impl AiRateWindows {
    /// 当前仍被跟踪的用户数（窗口回收是否生效的观测点）。
    #[cfg(test)]
    fn tracked_users(&self) -> usize {
        self.0.lock().unwrap().len()
    }

    /// 纯窗口判定：limit<=0 恒放行；放行时记录本次时间戳。
    /// now 由调用方传入，便于单测推演时间。
    fn check(&self, user_id: i64, limit: i64, now: Instant) -> bool {
        if limit <= 0 {
            return true;
        }
        let mut map = self.0.lock().unwrap();
        let cutoff = now - Duration::from_secs(60);
        // 顺手回收所有已完全过期的窗口：否则 HashMap 只增不减，
        // 每个来过一次的用户都会永久占一份内存。
        map.retain(|_, q| {
            while q.front().is_some_and(|t| *t < cutoff) {
                q.pop_front();
            }
            !q.is_empty()
        });
        let q = map.entry(user_id).or_default();
        if (q.len() as i64) >= limit {
            return false;
        }
        q.push_back(now);
        true
    }
}

/// AI 调用前置检查：读配置 → 滑动窗口判定 → 超限 429。
pub async fn ensure_ai_rate(state: &AppState, org_id: i64, user_id: i64) -> Result<(), ApiError> {
    let configured = system_setting::Entity::find()
        .filter(system_setting::Column::OrgId.eq(org_id))
        .filter(system_setting::Column::Key.eq(system_setting::KEY_AI_RATE_LIMIT_PER_MINUTE))
        .one(&state.db)
        .await?
        .and_then(|s| s.value.as_i64());
    let limit = resolve_limit(configured);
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
    fn unconfigured_falls_back_to_a_real_limit() {
        assert!(DEFAULT_AI_RATE_PER_MIN > 0, "默认必须限流，不能开箱裸奔");
        assert_eq!(resolve_limit(None), DEFAULT_AI_RATE_PER_MIN);
    }

    #[test]
    fn explicit_zero_still_means_unlimited() {
        // 管理后台写着"0=不限流"，显式配 0 的语义不能被兜底值改掉
        assert_eq!(resolve_limit(Some(0)), 0);
    }

    #[test]
    fn explicit_value_wins_over_default() {
        assert_eq!(resolve_limit(Some(120)), 120);
    }

    #[test]
    fn idle_user_windows_are_evicted() {
        let w = AiRateWindows::default();
        let t0 = Instant::now();
        w.check(1, 5, t0);
        w.check(2, 5, t0);
        assert_eq!(w.tracked_users(), 2);
        // 一小时后另一个用户来访：早已过期的窗口不该继续占着内存
        w.check(3, 5, t0 + Duration::from_secs(3600));
        assert_eq!(w.tracked_users(), 1, "过期用户窗口必须回收");
    }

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
