//! 在全新固定样本中核对真实 Git 驱动的暂存与撤回。

use std::{collections::BTreeMap, error::Error, fs, path::Path, process::Command};

use futures::executor::block_on;
use operlith_domain::traits::GitDriver as _;
use operlith_infra_git::GitDriverImpl;

type TestResult<T> = Result<T, Box<dyn Error>>;

fn check_environment() -> TestResult<()> {
    let allowed = [
        "GIT_CONFIG_NOSYSTEM",
        "GIT_CONFIG_SYSTEM",
        "GIT_CONFIG_GLOBAL",
        "GIT_ATTR_NOSYSTEM",
        "GIT_TERMINAL_PROMPT",
        "GIT_ALLOW_PROTOCOL",
    ];
    for (key, _) in std::env::vars_os() {
        let key = key.to_string_lossy();
        if key.starts_with("GIT_") && !allowed.contains(&key.as_ref()) {
            return Err("存在未允许的 Git 环境变量".into());
        }
    }
    for (key, value) in [
        ("GIT_CONFIG_NOSYSTEM", "1"),
        ("GIT_CONFIG_SYSTEM", "/dev/null"),
        ("GIT_CONFIG_GLOBAL", "/dev/null"),
        ("GIT_ATTR_NOSYSTEM", "1"),
        ("GIT_TERMINAL_PROMPT", "0"),
        ("GIT_ALLOW_PROTOCOL", ""),
    ] {
        if std::env::var(key).as_deref() != Ok(value) {
            return Err(format!("需要指定 {key}").into());
        }
    }
    Ok(())
}

fn git(repo: &Path, args: &[&str]) -> TestResult<Vec<u8>> {
    let output = Command::new("git")
        .arg("--no-optional-locks")
        .arg("--literal-pathspecs")
        .args([
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "core.fsmonitor=false",
        ])
        .arg("-C")
        .arg(repo)
        .args(args)
        .output()?;
    if !output.status.success() {
        return Err(format!("Git 核对失败，退出码 {:?}", output.status.code()).into());
    }
    Ok(output.stdout)
}

fn generate(root: &Path, size: usize) -> TestResult<()> {
    let script = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../scripts/git-test/generate-workload.py")
        .canonicalize()?;
    let output = Command::new("python3")
        .arg("-B")
        .arg(script)
        .args(["--size", &size.to_string(), "--directory"])
        .arg(root)
        .output()?;
    if !output.status.success() {
        return Err("固定样本生成失败".into());
    }
    Ok(())
}

fn paths(bytes: &[u8]) -> TestResult<Vec<String>> {
    bytes
        .split(|byte| *byte == 0)
        .filter(|entry| !entry.is_empty())
        .map(|entry| Ok(String::from_utf8(entry.to_vec())?))
        .collect()
}

fn index(repo: &Path) -> TestResult<BTreeMap<Vec<u8>, Vec<u8>>> {
    let bytes = git(repo, &["ls-files", "--stage", "-z"])?;
    let mut entries = BTreeMap::new();
    for entry in bytes
        .split(|byte| *byte == 0)
        .filter(|entry| !entry.is_empty())
    {
        let split = entry
            .iter()
            .position(|byte| *byte == b'\t')
            .ok_or("索引格式无效")?;
        entries.insert(entry[split + 1..].to_vec(), entry[..split].to_vec());
    }
    Ok(entries)
}

fn verify_workload(size: usize) -> TestResult<()> {
    check_environment()?;
    let temp = tempfile::Builder::new()
        .prefix("operlith-git-index-")
        .tempdir()?;
    let repo = temp.path().canonicalize()?.join("workload");
    generate(&repo, size)?;

    let initial_index = index(&repo)?;
    assert_eq!(initial_index.len(), size);
    let modified = paths(&git(&repo, &["diff", "--name-only", "-z", "--"])?)?;
    let staged = paths(&git(
        &repo,
        &["diff", "--cached", "--name-only", "-z", "--"],
    )?)?;
    let untracked = paths(&git(
        &repo,
        &["ls-files", "--others", "--exclude-standard", "-z"],
    )?)?;
    assert_eq!(modified.len(), 3);
    assert_eq!(staged.len(), 1);
    assert_eq!(untracked.len(), 1);
    let target = modified
        .iter()
        .find(|path| {
            fs::read(repo.join(path)).is_ok_and(|bytes| bytes == b"object 000000\nchanged 000000\n")
        })
        .ok_or("缺少固定目标路径")?;
    let files: BTreeMap<_, _> = modified
        .iter()
        .chain(&staged)
        .chain(&untracked)
        .map(|path| Ok((path.clone(), fs::read(repo.join(path))?)))
        .collect::<TestResult<_>>()?;
    let initial_diff = git(
        &repo,
        &["diff", "--binary", "--no-ext-diff", "--no-renames", "--"],
    )?;
    let initial_cached = git(
        &repo,
        &[
            "diff",
            "--cached",
            "--binary",
            "--no-ext-diff",
            "--no-renames",
            "--",
        ],
    )?;
    let initial_status = git(
        &repo,
        &["status", "--porcelain=v1", "-z", "--untracked-files=all"],
    )?;
    let target_blob = git(&repo, &["show", &format!("HEAD:{target}")])?;
    assert_eq!(target_blob, b"object 000000\n");

    let driver = GitDriverImpl::new();
    let id = block_on(driver.open_repo(&repo))?.id;
    block_on(driver.stage(&id, std::slice::from_ref(target)))?;
    assert_eq!(git(&repo, &["show", &format!(":{target}")])?, files[target]);
    let mut before_others = initial_index.clone();
    let mut after_others = index(&repo)?;
    assert!(before_others.remove(target.as_bytes()).is_some());
    assert!(after_others.remove(target.as_bytes()).is_some());
    assert_eq!(before_others, after_others, "其他索引条目不得变化");
    assert_eq!(
        paths(&git(
            &repo,
            &["diff", "--cached", "--name-only", "-z", "--"]
        )?)?
        .len(),
        2
    );
    for (path, content) in &files {
        assert_eq!(fs::read(repo.join(path))?, *content, "工作区内容不得变化");
    }

    block_on(driver.unstage(&id, std::slice::from_ref(target)))?;
    assert_eq!(index(&repo)?, initial_index, "撤回后索引应恢复");
    assert_eq!(git(&repo, &["show", &format!(":{target}")])?, target_blob);
    assert_eq!(
        git(
            &repo,
            &["diff", "--binary", "--no-ext-diff", "--no-renames", "--"]
        )?,
        initial_diff
    );
    assert_eq!(
        git(
            &repo,
            &[
                "diff",
                "--cached",
                "--binary",
                "--no-ext-diff",
                "--no-renames",
                "--"
            ]
        )?,
        initial_cached
    );
    assert_eq!(
        git(
            &repo,
            &["status", "--porcelain=v1", "-z", "--untracked-files=all"]
        )?,
        initial_status
    );
    for (path, content) in &files {
        assert_eq!(
            fs::read(repo.join(path))?,
            *content,
            "撤回不得改变工作区内容"
        );
    }
    block_on(driver.close_repo(&id))?;
    println!("固定样本 {size} 项，暂存与撤回索引及工作区核对通过");
    Ok(())
}

#[test]
#[ignore = "创建独立 1k Git 固定样本，显式运行"]
fn fixed_workload_stage_and_unstage_preserve_other_entries() -> TestResult<()> {
    verify_workload(1_000)
}

#[test]
#[ignore = "创建独立 10k Git 固定样本，显式运行"]
fn fixed_10k_workload_stage_and_unstage_preserve_other_entries() -> TestResult<()> {
    verify_workload(10_000)
}

#[test]
#[ignore = "创建独立 100k Git 固定样本，显式运行"]
fn fixed_100k_workload_stage_and_unstage_preserve_other_entries() -> TestResult<()> {
    verify_workload(100_000)
}
