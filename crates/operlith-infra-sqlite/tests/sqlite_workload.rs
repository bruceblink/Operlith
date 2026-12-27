//! 使用显式指定的合成数据库检查真实 SQLite 驱动。

use std::path::{Path, PathBuf};
use std::time::Instant;

use operlith_domain::entities::{ConnectionConfig, Query, Value};
use operlith_domain::traits::Driver;
use operlith_infra_sqlite::SqliteDriver;

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn workload_path(variable: &str) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let path = PathBuf::from(std::env::var_os(variable).ok_or_else(|| format!("缺少 {variable}"))?);
    if !path.is_absolute() || !path.is_file() {
        return Err(format!("{variable} 必须指向现有数据库的绝对路径").into());
    }
    Ok(path.canonicalize()?)
}

async fn check_workload(path: &Path, count: i64, digest: &str) -> TestResult {
    let path_text = path.to_str().ok_or("数据库路径必须为 UTF-8")?;
    let mut config = ConnectionConfig::new_sqlite("固定负载验证", path_text);
    // 启用驱动的只读语句检查，避免测试误写输入数据库。
    config.production = true;
    let driver = SqliteDriver::new();
    let meta = driver
        .execute(
            &config,
            &Query::new(
                "SELECT value FROM workload_meta WHERE key IN ('version', 'sha256') ORDER BY key",
            ),
        )
        .await?;
    if meta.rows.len() != 2
        || !matches!(meta.rows[0].values.first(), Some(Value::Text(value)) if value == digest)
        || !matches!(meta.rows[1].values.first(), Some(Value::Text(value)) if value == "1")
    {
        return Err("合成负载版本或摘要标识不匹配".into());
    }
    let total = driver
        .execute(&config, &Query::new("SELECT COUNT(*) FROM workload"))
        .await?;
    if !matches!(total.rows.first().and_then(|row| row.values.first()), Some(Value::Int(n)) if *n == count)
    {
        return Err("合成负载行数不匹配".into());
    }
    for (offset, sql) in [
        (0, "SELECT * FROM workload ORDER BY id LIMIT 101"),
        (
            100,
            "SELECT * FROM workload ORDER BY id LIMIT 101 OFFSET 100",
        ),
    ] {
        let started = Instant::now();
        let page = driver.execute(&config, &Query::new(sql)).await?;
        if offset == 0 {
            // Measure the real driver call, including connection and result decoding.
            println!(
                "P0_SQLITE_FIRST_PAGE {count} {}",
                started.elapsed().as_nanos()
            );
        }
        if page.columns.len() != 22 || page.rows.len() != 101 {
            return Err("分页列数或行数不匹配".into());
        }
        for (index, row) in page.rows.iter().enumerate() {
            if !matches!(row.values.first(), Some(Value::Int(id)) if *id == (offset + index + 1) as i64)
            {
                return Err("分页 ID 不匹配".into());
            }
        }
    }
    let limited = driver
        .execute(
            &config,
            &Query::new("SELECT * FROM workload ORDER BY id LIMIT 1000")
                .with_result_byte_limit(64 * 1024),
        )
        .await?;
    if !limited.truncated || limited.rows.is_empty() || limited.rows.len() >= 1000 {
        return Err("结果字节预算未截断查询".into());
    }
    let next = driver.execute(&config, &Query::new("SELECT 42")).await?;
    if !matches!(
        next.rows.first().and_then(|row| row.values.first()),
        Some(Value::Int(42))
    ) {
        return Err("截断后无法执行下一条查询".into());
    }
    println!(
        "{}：{count} 行，分页通过，预算截断 {} 行，后续查询通过",
        path.display(),
        limited.rows.len()
    );
    Ok(())
}

#[tokio::test]
#[ignore = "需要生成的本地合成 SQLite 数据库路径"]
async fn fixed_workload_pages_and_budget() -> TestResult {
    let small = workload_path("OPERLITH_SQLITE_WORKLOAD_10K")?;
    let large = workload_path("OPERLITH_SQLITE_WORKLOAD_100K")?;
    if small == large {
        return Err("两个规模必须使用不同数据库".into());
    }
    check_workload(
        &small,
        10_000,
        "b87d35f2fcc4c7d794a6f9bf275109e09956c18f5c22aaf6236d41c66465efa3",
    )
    .await?;
    check_workload(
        &large,
        100_000,
        "2fae7e69bd599c1853b984d0a0b22e47b18b0f9b78651d8a56624726a1ae594c",
    )
    .await
}
