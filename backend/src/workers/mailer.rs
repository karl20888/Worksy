use std::sync::Arc;

use lettre::{
    message::{header::ContentType, Mailbox},
    transport::smtp::{authentication::Credentials, AsyncSmtpTransport},
    AsyncTransport, Message, Tokio1Executor,
};
use sea_orm::{
    ActiveModelTrait, ActiveValue::Set, ColumnTrait, DatabaseConnection, EntityTrait, QueryFilter,
    QueryOrder, QuerySelect,
};
use tokio::time::{sleep, Duration};

use crate::{
    config::Config,
    entity::outbound_email::{
        self, STATUS_DEAD, STATUS_FAILED, STATUS_PENDING, STATUS_SENT,
    },
    services::notify::retry_delay,
    utils::time,
};

/// 启动后台邮件 worker。
/// 返回的 JoinHandle 在程序退出时可以 await。
pub fn spawn(db: DatabaseConnection, config: Arc<Config>) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        run(db, config).await;
    })
}

async fn run(db: DatabaseConnection, config: Arc<Config>) {
    let interval = Duration::from_secs(config.mailer.interval_secs.max(1));
    let batch_size = config.mailer.batch_size.max(1) as u64;
    let max_attempts = config.mailer.max_attempts.max(1);

    tracing::info!(
        "mailer worker started: interval={:?} batch={} max_attempts={} smtp_enabled={}",
        interval,
        batch_size,
        max_attempts,
        config.smtp.is_enabled()
    );

    loop {
        // 如果 SMTP 未配置，仍然空转——保留 pending 数据
        if config.smtp.is_enabled() {
            if let Err(e) = process_batch(&db, &config, batch_size, max_attempts).await {
                tracing::warn!("mailer batch error: {e}");
            }
        }

        tokio::select! {
            _ = sleep(interval) => {}
            _ = tokio::signal::ctrl_c() => {
                tracing::info!("mailer worker received ctrl-c, exiting");
                return;
            }
        }
    }
}

async fn process_batch(
    db: &DatabaseConnection,
    config: &Config,
    batch_size: u64,
    max_attempts: i32,
) -> anyhow::Result<()> {
    let now = time::now();
    let rows = outbound_email::Entity::find()
        .filter(outbound_email::Column::Status.eq(STATUS_PENDING))
        .filter(outbound_email::Column::NextRetryAt.lte(now))
        .order_by_asc(outbound_email::Column::NextRetryAt)
        .limit(batch_size)
        .all(db)
        .await?;

    if rows.is_empty() {
        return Ok(());
    }

    let transport = build_transport(config)?;

    for mail in rows {
        let send_result = send_one(&transport, config, &mail).await;
        let new_now = time::now();
        let mut am: outbound_email::ActiveModel = mail.clone().into();
        match send_result {
            Ok(()) => {
                am.status = Set(STATUS_SENT.to_string());
                am.last_error = Set(None);
                am.updated_at = Set(new_now);
                am.update(db).await.ok();
                tracing::info!("mail #{} sent to {}", mail.id, mail.to_address);
            }
            Err(e) => {
                let attempts = mail.attempts + 1;
                let next_status = if attempts >= max_attempts {
                    STATUS_DEAD
                } else {
                    STATUS_FAILED
                };
                am.attempts = Set(attempts);
                am.last_error = Set(Some(e.to_string()));
                am.status = Set(next_status.to_string());
                am.next_retry_at = Set(new_now + retry_delay(attempts));
                am.updated_at = Set(new_now);
                am.update(db).await.ok();
                tracing::warn!(
                    "mail #{} attempt {} failed: {}, status={}",
                    mail.id,
                    attempts,
                    e,
                    next_status
                );

                // 重新让 failed 转为 pending（除非已 dead），方便重试
                if next_status == STATUS_FAILED {
                    // 用 select-then-update 把 status 回到 pending
                    if let Ok(Some(refetched)) =
                        outbound_email::Entity::find_by_id(mail.id).one(db).await
                    {
                        let mut re_am: outbound_email::ActiveModel = refetched.into();
                        re_am.status = Set(STATUS_PENDING.to_string());
                        re_am.update(db).await.ok();
                    }
                }
            }
        }
    }
    Ok(())
}

async fn send_one(
    transport: &AsyncSmtpTransport<Tokio1Executor>,
    config: &Config,
    mail: &outbound_email::Model,
) -> anyhow::Result<()> {
    let from: Mailbox = config.smtp.from.parse()?;
    let to: Mailbox = mail.to_address.parse()?;

    let message = Message::builder()
        .from(from)
        .to(to)
        .subject(&mail.subject)
        .header(ContentType::TEXT_HTML)
        .body(mail.body_html.clone())?;

    transport.send(message).await?;
    Ok(())
}

fn build_transport(config: &Config) -> anyhow::Result<AsyncSmtpTransport<Tokio1Executor>> {
    let host = config
        .smtp
        .host
        .as_deref()
        .ok_or_else(|| anyhow::anyhow!("SMTP host not configured"))?;
    let mut builder =
        AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(host)?.port(config.smtp.port);
    if let (Some(u), Some(p)) = (config.smtp.user.as_ref(), config.smtp.pass.as_ref()) {
        builder = builder.credentials(Credentials::new(u.clone(), p.clone()));
    }
    Ok(builder.build())
}
