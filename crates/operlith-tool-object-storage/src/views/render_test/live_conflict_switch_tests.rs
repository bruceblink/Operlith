//! 真实上传冲突返回前切换挂载，确认后只更新原对象。

#[path = "live_conflict_driver.rs"]
mod driver;

use std::sync::atomic::Ordering;

use super::super::super::model::ObjectTransferStatus;
use super::*;
use driver::{DelayedConflict, Gate};
use operlith_app::ObjectStorageTransferTarget;

struct ReleaseOnDrop(Arc<Gate>);

impl Drop for ReleaseOnDrop {
    fn drop(&mut self) {
        self.0.release();
    }
}

fn exercise(
    cx: &mut TestAppContext,
    account: &ObjectStorageAccount,
    mounts: &[ObjectStorageMount],
    infra: Arc<ObjectStorageInfra>,
    replacement: &SeedFile,
) {
    let executor = cx.foreground_executor().clone();
    let a = mounts[0].clone();
    let b = mounts[1].clone();
    let verifier = ObjectStorageInfra::new().expect("独立读取驱动");
    let check = |expected_a: &str| {
        let result = executor.block_with_timeout(Duration::from_secs(30), async {
            let first = verifier
                .read_text_preview(&account.snapshot(), &a, "item.txt")
                .await?;
            let second = verifier
                .read_text_preview(&account.snapshot(), &b, "item.txt")
                .await?;
            Ok::<_, operlith_domain::error::ObjectStorageError>((first.content, second.content))
        });
        assert!(
            matches!(result, Ok(Ok((ref first, ref second))) if first == expected_a && second == "bbbbbbbbbbbb"),
            "独立回读内容不匹配"
        );
    };
    let gate = Arc::new(Gate::default());
    let _release = ReleaseOnDrop(gate.clone());
    let service = Arc::new(ObjectStorageService::new(
        Arc::new(DelayedConflict {
            real: infra,
            gate: gate.clone(),
        }),
        Arc::new(AccountStorage(account.clone())),
    ));
    let (view, visual) = add_workspace_window(cx, service);
    visual.simulate_resize(size(px(1440.0), px(900.0)));
    wait_until(visual, |visual| {
        view.read_with(visual, |view, _| !view.accounts.is_empty())
    });
    let account_row = Box::leak(format!("object-account-row-{}", account.id).into_boxed_str());
    click(visual, account_row);
    wait_until(visual, |visual| {
        view.read_with(visual, |view, _| !view.loading && view.mounts.len() == 2)
    });
    visual.update(|window, app| {
        view.update(app, |view, cx| view.select_mount(a.clone(), window, cx));
    });
    wait_until(visual, |visual| {
        view.read_with(visual, |view, _| {
            !view.loading
                && view.selected_mount.as_ref() == Some(&a)
                && view.entries.iter().any(|entry| entry.key == "item.txt")
        })
    });
    let target = ObjectStorageTransferTarget::new(account, a.clone());
    visual.update(|window, app| {
        view.update(app, |view, cx| {
            view.run_upload_to(
                target,
                replacement.0.clone(),
                "item.txt".into(),
                OverwritePolicy::Refuse,
                window,
                cx,
            );
        });
    });
    wait_until(visual, |_| gate.result.load(Ordering::Acquire) != 0);
    assert_eq!(
        gate.result.load(Ordering::Acquire),
        1,
        "真实上传必须返回冲突"
    );
    check("aaa");
    // 在真实冲突交给视图前，通过生产挂载选择动作切换到 B。
    visual.update(|window, app| {
        view.update(app, |view, cx| view.select_mount(b.clone(), window, cx));
    });
    wait_until(visual, |visual| {
        view.read_with(visual, |view, _| {
            !view.loading
                && view.selected_mount.as_ref() == Some(&b)
                && view
                    .entries
                    .iter()
                    .any(|entry| entry.key == "item.txt" && entry.size == Some(12))
        })
    });
    gate.release();
    wait_until(visual, |visual| {
        view.read_with(visual, |view, _| {
            view.pending_upload
                .as_ref()
                .is_some_and(|p| p.target.mount == a)
        }) && visual.debug_bounds("operlith-confirm-ok").is_some()
    });
    check("aaa");
    click(visual, "operlith-confirm-ok");
    wait_until(visual, |visual| {
        view.read_with(visual, |view, _| {
            view.pending_upload.is_none()
                && view.transfer_history.iter().any(|entry| {
                    entry.mount_id == a.id
                        && entry.key == "item.txt"
                        && entry.status == ObjectTransferStatus::Completed
                })
        })
    });
    assert!(view.read_with(visual, |view, _| view.selected_mount.as_ref() == Some(&b)));
    check("replacement-content");
    let shutdown = executor.block_with_timeout(Duration::from_secs(30), verifier.shutdown());
    assert!(matches!(shutdown, Ok(Ok(()))), "独立读取驱动关闭失败");
}

#[gpui_kit::test]
#[ignore = "需要独立本机 RustFS、专属桶和本轮合成凭据"]
fn real_upload_conflict_keeps_original_mount_after_switch(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let mut account = account().expect("需要有效的专属 S3 测试配置");
    account.read_only = false;
    let mut other = ManualBucket::new(&account.manual_buckets[0].name, "us-east-1");
    other.root_prefix = Some("scope-b/".into());
    account.manual_buckets.push(other);
    account.validate().expect("两个专属挂载应有效");
    let mounts = configured_mounts(&account).expect("配置专属挂载");
    let infra = Arc::new(ObjectStorageInfra::new().expect("初始化对象存储"));
    let replacement = SeedFile::create(&mounts[0].bucket, "replacement", b"replacement-content")
        .expect("创建替换文件");
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        seed(cx, &infra, &account, &mounts[0]);
        exercise(cx, &account, &mounts, infra.clone(), &replacement);
    }));
    let executor = cx.foreground_executor().clone();
    let cleanup = executor.block_with_timeout(Duration::from_secs(30), async {
        for mount in &mounts {
            infra.delete(&account.snapshot(), mount, "item.txt").await?;
        }
        infra.shutdown().await
    });
    assert!(matches!(cleanup, Ok(Ok(()))), "专属对象清理失败");
    if let Err(payload) = result {
        std::panic::resume_unwind(payload);
    }
}
