use chrono::{DateTime, FixedOffset, Utc};

/// 默认时区：Asia/Shanghai (+08:00)。
pub fn shanghai_offset() -> FixedOffset {
    FixedOffset::east_opt(8 * 3600).expect("static offset")
}

/// 当前时间（带时区偏移），用于所有 created_at / updated_at 字段。
pub fn now() -> DateTime<FixedOffset> {
    Utc::now().with_timezone(&shanghai_offset())
}
