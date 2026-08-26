//! 配置快照导入/导出（不含密钥）。

use std::collections::BTreeMap;

use anyhow::Result;
use sqlx::SqlitePool;

use crate::crypto::Crypto;
use crate::models::{
    ConfigSnapshot, EnvironmentExport, ModelPricingRow, ProviderExport, SubscriptionAccountExport,
    SubscriptionPlatform,
};

use super::routing::list_routes;
use super::settings::{get_settings, update_settings};
use super::subscriptions::{set_default_subscription_account_inner, valid_workspace_id};
use super::util::{epoch_nanos, epoch_secs};

pub async fn export_config(db: &SqlitePool) -> Result<ConfigSnapshot> {
    let providers = sqlx::query_as::<_, ProviderExport>(
        "SELECT id, name, protocol, base_url, enabled, weight, timeout_ms, environment_id FROM providers ORDER BY weight DESC",
    )
    .fetch_all(db)
    .await?;
    let routes = list_routes(db).await?;
    let settings = get_settings(db).await?;
    let pricing = sqlx::query_as::<_, ModelPricingRow>(
        "SELECT model, input_per_1k, output_per_1k, cache_creation_input_per_1k, cache_read_input_per_1k
         FROM model_pricing ORDER BY model",
    )
    .fetch_all(db)
    .await?;
    let subscription_accounts = sqlx::query_as::<_, (String, String, String, bool)>(
        "SELECT platform, label, credential_meta, is_default FROM subscription_accounts ORDER BY platform, is_default DESC, label",
    )
    .fetch_all(db)
    .await?
    .into_iter()
    .map(|(platform, label, meta, is_default)| SubscriptionAccountExport {
        platform,
        label,
        meta: serde_json::from_str(&meta).unwrap_or_default(),
        is_default,
    })
    .collect();
    // 环境导出：headers 反序列化为 map 形态（快照里可读性更好）
    let environments = sqlx::query_as::<_, (String, String, String)>(
        "SELECT id, name, headers FROM environments ORDER BY name",
    )
    .fetch_all(db)
    .await?
    .into_iter()
    .map(|(id, name, headers)| EnvironmentExport {
        id,
        name,
        headers: serde_json::from_str(&headers).unwrap_or_default(),
    })
    .collect();
    Ok(ConfigSnapshot { version: 1, providers, routes, settings, pricing, subscription_accounts, oc_accounts: vec![], environments })
}

pub async fn import_config(db: &SqlitePool, crypto: &Crypto, snap: &ConfigSnapshot) -> Result<()> {
    let now = epoch_secs();
    // 先导环境再导 providers：providers.environment_id 引用先落库才不悬空
    for f in &snap.environments {
        let headers_json = serde_json::to_string(&f.headers)?;
        sqlx::query(
            "INSERT INTO environments (id,name,headers,created_at) VALUES (?,?,?,?)
             ON CONFLICT(id) DO UPDATE SET name=excluded.name,headers=excluded.headers",
        )
        .bind(&f.id)
        .bind(&f.name)
        .bind(&headers_json)
        .bind(now)
        .execute(db)
        .await?;
    }
    for p in &snap.providers {
        sqlx::query(
            "INSERT INTO providers (id,name,protocol,base_url,enabled,weight,timeout_ms,environment_id,created_at)
             VALUES (?,?,?,?,?,?,?,?,?)
             ON CONFLICT(id) DO UPDATE SET name=excluded.name,protocol=excluded.protocol,
             base_url=excluded.base_url,enabled=excluded.enabled,weight=excluded.weight,timeout_ms=excluded.timeout_ms,environment_id=excluded.environment_id",
        )
        .bind(&p.id)
        .bind(&p.name)
        .bind(&p.protocol)
        .bind(&p.base_url)
        .bind(p.enabled)
        .bind(p.weight)
        .bind(p.timeout_ms)
        .bind(&p.environment_id)
        .bind(now)
        .execute(db)
        .await?;
    }
    sqlx::query("DELETE FROM route_targets").execute(db).await?;
    sqlx::query("DELETE FROM route_rules").execute(db).await?;
    for r in &snap.routes {
        let rid = if r.id.is_empty() { format!("r-{}", epoch_nanos()) } else { r.id.clone() };
        sqlx::query("INSERT INTO route_rules (id,alias,strategy,enabled,created_at) VALUES (?,?,?,?,?)")
            .bind(&rid)
            .bind(&r.alias)
            .bind(&r.strategy)
            .bind(r.enabled)
            .bind(now)
            .execute(db)
            .await?;
        for t in &r.targets {
            sqlx::query(
                "INSERT INTO route_targets (id,rule_id,provider_id,model,weight,position,created_at) VALUES (?,?,?,?,?,?,?)",
            )
            .bind(format!("rt-{}", epoch_nanos()))
            .bind(&rid)
            .bind(&t.provider_id)
            .bind(&t.model)
            .bind(t.weight)
            .bind(t.position)
            .bind(now)
            .execute(db)
            .await?;
        }
    }
    update_settings(
        db,
        &snap.settings.listen_host,
        snap.settings.port,
        snap.settings.log_body,
        snap.settings.log_retention_days,
        snap.settings.key_cooldown_enabled,
        snap.settings.log_to_file,
        snap.settings.retry_max,
        snap.settings.retry_base_ms,
        snap.settings.health_check_interval_secs,
    )
    .await?;
    for p in &snap.pricing {
        sqlx::query(
            "INSERT INTO model_pricing (id,model,input_per_1k,output_per_1k,cache_creation_input_per_1k,cache_read_input_per_1k,currency,updated_at)
             VALUES (?, ?, ?, ?, ?, ?, 'USD', ?)
             ON CONFLICT(model) DO UPDATE SET input_per_1k=excluded.input_per_1k, output_per_1k=excluded.output_per_1k,
             cache_creation_input_per_1k=excluded.cache_creation_input_per_1k, cache_read_input_per_1k=excluded.cache_read_input_per_1k",
        )
        .bind(format!("mp-{}", p.model))
        .bind(&p.model)
        .bind(p.input_per_1k)
        .bind(p.output_per_1k)
        .bind(p.cache_creation_input_per_1k)
        .bind(p.cache_read_input_per_1k)
        .bind(now)
        .execute(db)
        .await?;
    }
    // 订阅账号导入：仅元数据（platform/label/meta/is_default），凭据已剥离，
    // 用空串加密占位，导入后需在页面补凭据。默认账号唯一由 set_default_subscription_account 保障。
    // 旧版导出文件的 oc_accounts 字段在此转换为 opencode 平台账号，走同一插入路径（向后兼容）。
    let legacy_oc = snap.oc_accounts.iter().map(|a| SubscriptionAccountExport {
        platform: "opencode".to_string(),
        label: a.label.clone(),
        meta: BTreeMap::from([("workspace_id".to_string(), a.workspace_id.clone())]),
        is_default: a.is_default,
    });
    let accounts: Vec<SubscriptionAccountExport> = snap
        .subscription_accounts
        .iter()
        .cloned()
        .chain(legacy_oc)
        .collect();
    for acc in &accounts {
        // 未知平台不导入（避免落库后查询分发失败）
        if SubscriptionPlatform::parse(&acc.platform).is_none() {
            continue;
        }
        // opencode 的 workspace_id 复用录入侧校验：导入文件可能来自他人，畸形值（如
        // "../x" 形态）会被 fetcher 直接拼进 https://opencode.ai/workspace/{id}/go，
        // 不得绕过 validate_subscription_credential 的防线落库。
        if acc.platform == "opencode"
            && !valid_workspace_id(acc.meta.get("workspace_id").map(String::as_str).unwrap_or(""))
        {
            tracing::warn!(label = %acc.label, "导入账号 workspace_id 非法，跳过该账号");
            continue;
        }
        let meta_json = serde_json::to_string(&acc.meta)?;
        // 幂等去重：同一快照重复导入不得叠加账号（每次随机 id 会让 INSERT OR IGNORE
        // 永不冲突）。按 (platform, label, credential_meta) 判存在，与下方默认账号
        // 恢复的查找口径一致。
        let dup: Option<(String,)> = sqlx::query_as(
            "SELECT id FROM subscription_accounts
             WHERE platform = ? AND label = ? AND credential_meta = ? LIMIT 1",
        )
        .bind(&acc.platform)
        .bind(&acc.label)
        .bind(&meta_json)
        .fetch_optional(db)
        .await?;
        if dup.is_some() {
            continue;
        }
        let id = format!("sa-{}", epoch_nanos());
        let (cipher, nonce) = crypto.encrypt(b"")?;
        sqlx::query(
            "INSERT OR IGNORE INTO subscription_accounts
             (id,platform,label,credential_cipher,credential_nonce,credential_meta,is_default,created_at,updated_at)
             VALUES (?,?,?,?,?,?,?,?,?)",
        )
        .bind(&id)
        .bind(&acc.platform)
        .bind(&acc.label)
        .bind(&cipher)
        .bind(&nonce)
        .bind(&meta_json)
        .bind(false) // 默认标记稍后统一处理，避免唯一索引冲突
        .bind(now)
        .bind(now)
        .execute(db)
        .await?;
    }
    // 各平台分别恢复默认账号：导出的默认账号若有多个，仅保留第一个设默认（避免唯一索引报错）
    let platforms: std::collections::BTreeSet<&str> =
        accounts.iter().map(|a| a.platform.as_str()).collect();
    for platform in platforms {
        let Some(default) = accounts
            .iter()
            .find(|a| a.platform == platform && a.is_default)
        else {
            continue;
        };
        let meta_json = serde_json::to_string(&default.meta)?;
        let target: Option<(String,)> = sqlx::query_as(
            "SELECT id FROM subscription_accounts WHERE platform = ? AND label = ? AND credential_meta = ? ORDER BY created_at LIMIT 1",
        )
        .bind(platform)
        .bind(&default.label)
        .bind(&meta_json)
        .fetch_optional(db)
        .await?;
        if let Some((id,)) = target {
            let _ = set_default_subscription_account_inner(db, &id).await;
        }
    }
    Ok(())
}
