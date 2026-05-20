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
            .unwrap_or_else(|_| "20971520".into())
            .parse()?;
        let static_dir = env::var("STATIC_DIR").ok().filter(|s| !s.is_empty());

        let smtp = SmtpConfig {
            host: env::var("SMTP_HOST").ok().filter(|s| !s.is_empty()),
            port: env::var("SMTP_PORT")
                .unwrap_or_else(|_| "587".into())
                .parse()
                .unwrap_or(587),
            user: env::var("SMTP_USER").ok().filter(|s| !s.is_empty()),
            pass: env::var("SMTP_PASS").ok().filter(|s| !s.is_empty()),
            from: env::var("SMTP_FROM")
                .unwrap_or_else(|_| "Worksy <no-reply@worksy.local>".into()),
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
            smtp,
            mailer,
        })
    }
}
