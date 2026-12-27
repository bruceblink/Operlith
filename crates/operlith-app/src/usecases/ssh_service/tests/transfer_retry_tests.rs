//! 核对未知上传的后续重试始终绑定原连接和本地文件。

use super::*;

fn unknown_upload() -> (SshService, SshProfile, tempfile::NamedTempFile, TransferId) {
    let source = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(source.path(), b"original").unwrap();
    let mut profile = SshProfile::new("test", "server.example");
    profile.remote_platform = RemotePlatformPreference::Linux;
    let service = SshService::new(Arc::new(TerminalDriver), Arc::new(NoopStorage::default()));
    futures::executor::block_on(service.save_profile(&profile)).unwrap();
    let id = service
        .enqueue_upload(&profile, source.path(), "/target")
        .unwrap();
    service.transfers.begin(&id).unwrap();
    let snapshot = futures::executor::block_on(transfer_review::UploadReviewSource::capture(
        &profile,
        &profile,
        "/target",
        source.path(),
    ))
    .unwrap();
    service
        .transfers
        .state
        .lock()
        .reviews
        .insert(id.clone(), snapshot);
    service.transfers.finish(
        &id,
        &Err(DomainError::SftpCommitUnknown("结果未知".into())),
        Vec::new(),
    );
    assert!(!futures::executor::block_on(service.review_upload_commit(&id)).unwrap());
    (service, profile, source, id)
}

#[test]
fn failed_or_cancelled_retries_keep_the_original_upload_identity() {
    for cancelled in [false, true] {
        for change_host in [false, true] {
            let (service, profile, source, id) = unknown_upload();
            let retry = service.retry_transfer(&id).unwrap();
            service.transfers.begin(&retry).unwrap();
            let error = if cancelled {
                DomainError::Cancelled("已取消".into())
            } else {
                DomainError::Forbidden("权限不足".into())
            };
            service.transfers.finish(&retry, &Err(error), Vec::new());
            if change_host {
                let mut changed = profile.clone();
                changed.host = "other.example".into();
                futures::executor::block_on(service.storage.save_ssh_profile(&changed)).unwrap();
            } else {
                std::fs::write(source.path(), b"replacement").unwrap();
            }
            let next = service.retry_transfer(&retry).unwrap();
            assert!(
                futures::executor::block_on(
                    service.execute_transfer(&next, OverwritePolicy::Overwrite)
                )
                .is_err(),
                "cancelled={cancelled}, change_host={change_host}"
            );
        }
    }
}

#[test]
fn queued_retry_cancellation_keeps_identity_until_explicit_clear() {
    let (service, profile, source, id) = unknown_upload();
    let retry = service.retry_transfer(&id).unwrap();
    assert!(service.cancel_transfer(&retry));
    assert!(service.transfers.state.lock().reviews.contains_key(&retry));
    let next = service.retry_transfer(&retry).unwrap();
    let mut changed = profile;
    changed.host = "other.example".into();
    futures::executor::block_on(service.storage.save_ssh_profile(&changed)).unwrap();
    assert!(
        futures::executor::block_on(service.execute_transfer(&next, OverwritePolicy::Overwrite))
            .is_err()
    );
    service.clear_finished_transfers();
    let state = service.transfers.state.lock();
    assert!(!state.reviews.contains_key(&retry));
    assert!(state.reviews.contains_key(&id));
    drop(state);
    drop(source);
}

#[test]
fn successful_bound_retry_releases_its_snapshot() {
    let (service, _, _source, id) = unknown_upload();
    let retry = service.retry_transfer(&id).unwrap();
    futures::executor::block_on(service.execute_transfer(&retry, OverwritePolicy::Overwrite))
        .unwrap();
    let state = service.transfers.state.lock();
    assert!(!state.reviews.contains_key(&retry));
    assert!(state.reviews.contains_key(&id));
}

#[test]
fn ordinary_failed_upload_retry_remains_unbound() {
    let source = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(source.path(), b"original").unwrap();
    let mut profile = SshProfile::new("test", "server.example");
    profile.remote_platform = RemotePlatformPreference::Linux;
    let service = SshService::new(Arc::new(TerminalDriver), Arc::new(NoopStorage::default()));
    futures::executor::block_on(service.save_profile(&profile)).unwrap();
    let id = service
        .enqueue_upload(&profile, source.path(), "/target")
        .unwrap();
    service.transfers.begin(&id).unwrap();
    let snapshot = futures::executor::block_on(transfer_review::UploadReviewSource::capture(
        &profile,
        &profile,
        "/target",
        source.path(),
    ))
    .unwrap();
    service
        .transfers
        .state
        .lock()
        .reviews
        .insert(id.clone(), snapshot);
    service.transfers.finish(
        &id,
        &Err(DomainError::Forbidden("权限不足".into())),
        Vec::new(),
    );
    let mut changed = profile;
    changed.host = "other.example".into();
    futures::executor::block_on(service.storage.save_ssh_profile(&changed)).unwrap();
    let retry = service.retry_transfer(&id).unwrap();
    assert!(
        futures::executor::block_on(service.execute_transfer(&retry, OverwritePolicy::Refuse))
            .is_ok()
    );
}
