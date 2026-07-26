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

/// 限流桶：状态轮询与真正产生 LLM 计费的生成请求分开计数。
/// 前端视频轮询每 8s 一次（7.5 次/分），跟生成共用一个桶会直接吃掉用户四分之一配额，
/// 多条视频并行恢复时甚至把用户自己的聊天打成 429。
#[derive(PartialEq, Eq, Hash, Clone, Copy, Debug)]
pub enum RateBucket {
    Generate,
    Poll,
}

/// 轮询桶相对生成桶放宽的倍数。
const POLL_RATE_MULTIPLIER: i64 = 8;

/// 每用户请求时间戳滑动窗口（按桶隔离）。
#[derive(Default)]
pub struct AiRateWindows(Mutex<HashMap<(RateBucket, i64), VecDeque<Instant>>>);

impl AiRateWindows {
    /// 当前仍被跟踪的用户数（窗口回收是否生效的观测点）。
    #[cfg(test)]
    fn tracked_users(&self) -> usize {
        self.0.lock().unwrap().len()
    }

    /// 纯窗口判定：limit<=0 恒放行；放行时记录本次时间戳。
    /// now 由调用方传入，便于单测推演时间。
    fn check(&self, bucket: RateBucket, user_id: i64, limit: i64, now: Instant) -> bool {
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
        let q = map.entry((bucket, user_id)).or_default();
        if (q.len() as i64) >= limit {
            return false;
        }
        q.push_back(now);
        true
    }
}

/// 状态轮询前置检查：走独立的宽松桶，不占用户的生成配额。
pub async fn ensure_ai_poll_rate(
    state: &AppState,
    org_id: i64,
    user_id: i64,
) -> Result<(), ApiError> {
    ensure_rate(state, org_id, user_id, RateBucket::Poll).await
}

/// AI 调用前置检查：读配置 → 滑动窗口判定 → 超限 429。
pub async fn ensure_ai_rate(state: &AppState, org_id: i64, user_id: i64) -> Result<(), ApiError> {
    ensure_rate(state, org_id, user_id, RateBucket::Generate).await
}

async fn ensure_rate(
    state: &AppState,
    org_id: i64,
    user_id: i64,
    bucket: RateBucket,
) -> Result<(), ApiError> {
    let configured = system_setting::Entity::find()
        .filter(system_setting::Column::OrgId.eq(org_id))
        .filter(system_setting::Column::Key.eq(system_setting::KEY_AI_RATE_LIMIT_PER_MINUTE))
        .one(&state.db)
        .await?
        .and_then(|s| s.value.as_i64());
    let limit = bucket_limit(resolve_limit(configured), bucket);
    if state.ai_rate.check(bucket, user_id, limit, Instant::now()) {
        Ok(())
    } else {
        Err(ApiError::TooManyRequests(format!(
            "AI 调用太频繁：每用户每分钟最多 {limit} 次，请稍后再试"
        )))
    }
}

/// 轮询桶按倍数放宽：它只是查状态，不产生 LLM 计费。
fn bucket_limit(limit: i64, bucket: RateBucket) -> i64 {
    match bucket {
        RateBucket::Generate => limit,
        // limit<=0 表示不限流，放大后必须仍是不限流
        RateBucket::Poll if limit > 0 => limit.saturating_mul(POLL_RATE_MULTIPLIER),
        RateBucket::Poll => limit,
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
        w.check(RateBucket::Generate, 1, 5, t0);
        w.check(RateBucket::Generate, 2, 5, t0);
        assert_eq!(w.tracked_users(), 2);
        // 一小时后另一个用户来访：早已过期的窗口不该继续占着内存
        w.check(RateBucket::Generate, 3, 5, t0 + Duration::from_secs(3600));
        assert_eq!(w.tracked_users(), 1, "过期用户窗口必须回收");
    }

    #[test]
    fn zero_limit_always_allows() {
        let w = AiRateWindows::default();
        let now = Instant::now();
        for _ in 0..100 {
            assert!(w.check(RateBucket::Generate, 1, 0, now));
        }
        // 负数同样视为不限流
        assert!(w.check(RateBucket::Generate, 1, -1, now));
    }

    #[test]
    fn polling_does_not_consume_generate_quota() {
        let w = AiRateWindows::default();
        let t0 = Instant::now();
        // 轮询把自己的桶打满
        for i in 0..2 {
            assert!(w.check(RateBucket::Poll, 5, 2, t0 + Duration::from_secs(i)));
        }
        assert!(!w.check(RateBucket::Poll, 5, 2, t0 + Duration::from_secs(3)));
        // 生成桶必须毫发无伤——否则查状态就能把用户的生成额度吃光
        assert!(w.check(RateBucket::Generate, 5, 2, t0 + Duration::from_secs(3)));
    }

    #[test]
    fn poll_bucket_is_looser_than_generate() {
        assert_eq!(bucket_limit(30, RateBucket::Generate), 30);
        assert_eq!(
            bucket_limit(30, RateBucket::Poll),
            30 * POLL_RATE_MULTIPLIER
        );
    }

    #[test]
    fn unlimited_stays_unlimited_in_poll_bucket() {
        // 放大不能把"不限流"变成有限
        assert_eq!(bucket_limit(0, RateBucket::Poll), 0);
        assert_eq!(bucket_limit(-1, RateBucket::Poll), -1);
    }

    #[test]
    fn over_limit_rejected_then_window_slides() {
        let w = AiRateWindows::default();
        let t0 = Instant::now();
        assert!(w.check(RateBucket::Generate, 7, 2, t0));
        assert!(w.check(RateBucket::Generate, 7, 2, t0 + Duration::from_secs(1)));
        // 第 3 次（窗口内）拒绝
        assert!(!w.check(RateBucket::Generate, 7, 2, t0 + Duration::from_secs(2)));
        // 61s 后最早一条滑出窗口 → 放行
        assert!(w.check(RateBucket::Generate, 7, 2, t0 + Duration::from_secs(61)));
        // 用户隔离：别的用户不受影响
        assert!(w.check(RateBucket::Generate, 8, 2, t0 + Duration::from_secs(2)));
    }
}
