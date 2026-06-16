use std::env;

#[derive(Debug, Clone)]
pub struct Config {
    pub host: String,
    pub port: u16,
    pub database_url: String,
    pub jwt_secret: String,
    pub jwt_expiry_hours: i64,
    pub upload_dir: String,
    pub max_upload_bytes: usize,
    pub static_dir: Option<String>,
    /// 生产单端口：画板子应用 dist 目录（挂到 /excalidraw）；None = 不托管（dev 走 vite 代理）
    pub excalidraw_static_dir: Option<String>,
    /// 设计子应用（OpenPencil）dist 目录（挂到 /openpencil）；None = 不托管。
    /// 与 excalidraw 不同：OpenPencil 是 vendored 第三方静态站，dev+prod 都由 backend 直接托管 dist。
    pub openpencil_static_dir: Option<String>,
    /// CORS 来源白名单（逗号分隔）；None = permissive（仅限开发）
    pub allowed_origins: Option<Vec<String>>,
    pub smtp: SmtpConfig,
    pub mailer: MailerConfig,
}

#[derive(Debug, Clone)]
pub struct SmtpConfig {
    pub host: Option<String>,
    pub port: u16,
    pub user: Option<String>,
    pub pass: Option<String>,
    pub from: String,
}

impl SmtpConfig {
    pub fn is_enabled(&self) -> bool {
        self.host.as_deref().map(|s| !s.is_empty()).unwrap_or(false)
    }
}

#[derive(Debug, Clone)]
pub struct MailerConfig {
    pub interval_secs: u64,
    pub batch_size: u32,
    pub max_attempts: i32,
}

impl Config {
    pub fn from_env() -> anyhow::Result<Self> {
        let host = env::var("HOST").unwrap_or_else(|_| "0.0.0.0".into());
        let port: u16 = env::var("PORT").unwrap_or_else(|_| "8080".into()).parse()?;
        let database_url = env::var("DATABASE_URL")?;
        let jwt_secret = env::var("JWT_SECRET")?;
        let jwt_expiry_hours: i64 = env::var("JWT_EXPIRY_HOURS")
            .unwrap_or_else(|_| "72".into())
            .parse()?;
        let upload_dir = env::var("UPLOAD_DIR").unwrap_or_else(|_| "./storage/uploads".into());
        let max_upload_bytes: usize = env::var("MAX_UPLOAD_BYTES")
            .unwrap_or_else(|_| "52428800".into()) // 50MB：容纳 PPT / 高清 PDF 等资料
            .parse()?;
        let static_dir = env::var("STATIC_DIR").ok().filter(|s| !s.is_empty());
        let excalidraw_static_dir = env::var("EXCALIDRAW_STATIC_DIR")
            .ok()
            .filter(|s| !s.is_empty());
        let openpencil_static_dir = env::var("OPENPENCIL_STATIC_DIR")
            .ok()
            .filter(|s| !s.is_empty());
        let allowed_origins = env::var("ALLOWED_ORIGINS")
            .ok()
            .map(|s| {
                s.split(',')
                    .map(|o| o.trim().to_string())
                    .filter(|o| !o.is_empty())
                    .collect::<Vec<_>>()
            })
            .filter(|v| !v.is_empty());

        let smtp = SmtpConfig {
            host: env::var("SMTP_HOST").ok().filter(|s| !s.is_empty()),
            port: env::var("SMTP_PORT")
                .unwrap_or_else(|_| "587".into())
                .parse()
                .unwrap_or(587),
            user: env::var("SMTP_USER").ok().filter(|s| !s.is_empty()),
            pass: env::var("SMTP_PASS").ok().filter(|s| !s.is_empty()),
            from: env::var("SMTP_FROM").unwrap_or_else(|_| "Worksy <no-reply@worksy.local>".into()),
        };

        let mailer = MailerConfig {
            interval_secs: env::var("MAILER_INTERVAL_SECS")
                .unwrap_or_else(|_| "5".into())
                .parse()
                .unwrap_or(5),
            batch_size: env::var("MAILER_BATCH_SIZE")
                .unwrap_or_else(|_| "20".into())
                .parse()
                .unwrap_or(20),
            max_attempts: env::var("MAILER_MAX_ATTEMPTS")
                .unwrap_or_else(|_| "5".into())
                .parse()
                .unwrap_or(5),
        };

        Ok(Self {
            host,
            port,
            database_url,
            jwt_secret,
            jwt_expiry_hours,
            upload_dir,
            max_upload_bytes,
            static_dir,
            excalidraw_static_dir,
            openpencil_static_dir,
            allowed_origins,
            smtp,
            mailer,
        })
    }
}

/// .env.example 自带的占位密钥；照抄上线等于密钥公开。
pub const JWT_PLACEHOLDER: &str = "please-change-me-in-production";

/// 占位值或 <32 字节视为弱密钥（HS256 建议至少 32 字节随机）。
pub fn jwt_secret_is_weak(secret: &str) -> bool {
    secret == JWT_PLACEHOLDER || secret.len() < 32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weak_jwt_secret_detection() {
        assert!(jwt_secret_is_weak(JWT_PLACEHOLDER));
        assert!(jwt_secret_is_weak(""));
        assert!(jwt_secret_is_weak("short-secret"));
        assert!(!jwt_secret_is_weak(&"x".repeat(32)));
        assert!(!jwt_secret_is_weak(
            "f3a9c2e8b1d4076a5e9c8b2d4f6a1e3c5b7d9f0a2c4e6b8d"
        ));
    }
}
