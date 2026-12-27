use super::*;
use operlith_domain::entities::SshPortForward;

fn record_review_source(service: &SshService, id: &TransferId, profile: &SshProfile, path: &Path) {
    let source = futures::executor::block_on(transfer_review::UploadReviewSource::capture(
        profile, profile, "/target", path,
    ))
    .unwrap();
    service
        .transfers
        .state
        .lock()
        .reviews
        .insert(id.clone(), source);
}

#[test]
fn unknown_upload_requires_readback_before_retry_or_removal() {
    use std::io::Write as _;

    for (contents, matches_remote) in [
        (b"preview".as_slice(), true),
        (b"changed".as_slice(), false),
    ] {
        let mut source = tempfile::NamedTempFile::new().unwrap();
        source.write_all(contents).unwrap();
        let profile = SshProfile::new("test", "server.example");
        let service = SshService::new(Arc::new(TerminalDriver), Arc::new(NoopStorage::default()));
        futures::executor::block_on(service.save_profile(&profile)).unwrap();
        let id = service
            .enqueue_upload(&profile, source.path(), "/target")
            .unwrap();
        service.transfers.begin(&id).unwrap();
        record_review_source(&service, &id, &profile, source.path());
        service.transfers.finish(
            &id,
            &Err(DomainError::SftpCommitUnknown("结果未知".into())),
            Vec::new(),
        );
        assert!(service.retry_transfer(&id).is_err());
        service.clear_finished_transfers();
        assert_eq!(service.transfer_tasks().len(), 1);
        assert_eq!(
            futures::executor::block_on(service.review_upload_commit(&id)).unwrap(),
            matches_remote
        );
        let task = service.transfer_tasks().remove(0);
        if matches_remote {
            assert_eq!(task.status, TransferStatus::Completed);
            assert!(service.retry_transfer(&id).is_err());
        } else {
            assert_eq!(task.commit_review, Some(SftpCommitReview::Different));
            service.clear_finished_transfers();
            assert_eq!(service.transfer_tasks().len(), 1);
            assert!(service.retry_transfer(&id).is_ok());
        }
    }
}

#[test]
fn failed_upload_review_keeps_retry_blocked() {
    let source = tempfile::NamedTempFile::new().unwrap();
    let path = source.path().to_path_buf();
    let profile = SshProfile::new("test", "server.example");
    let service = SshService::new(Arc::new(TerminalDriver), Arc::new(NoopStorage::default()));
    futures::executor::block_on(service.save_profile(&profile)).unwrap();
    let id = service.enqueue_upload(&profile, &path, "/target").unwrap();
    service.transfers.begin(&id).unwrap();
    record_review_source(&service, &id, &profile, &path);
    service.transfers.finish(
        &id,
        &Err(DomainError::SftpCommitUnknown("结果未知".into())),
        Vec::new(),
    );
    drop(source);
    assert!(futures::executor::block_on(service.review_upload_commit(&id)).is_err());
    assert_eq!(
        service.transfer_tasks()[0].commit_review,
        Some(SftpCommitReview::Required)
    );
    assert!(service.retry_transfer(&id).is_err());
}

#[test]
fn changed_source_or_host_cannot_confirm_upload() {
    for change_host in [false, true] {
        let source = tempfile::NamedTempFile::new().unwrap();
        let profile = SshProfile::new("test", "server.example");
        let service = SshService::new(Arc::new(TerminalDriver), Arc::new(NoopStorage::default()));
        futures::executor::block_on(service.save_profile(&profile)).unwrap();
        let id = service
            .enqueue_upload(&profile, source.path(), "/target")
            .unwrap();
        service.transfers.begin(&id).unwrap();
        record_review_source(&service, &id, &profile, source.path());
        service.transfers.finish(
            &id,
            &Err(DomainError::SftpCommitUnknown("结果未知".into())),
            Vec::new(),
        );
        if change_host {
            let mut changed = profile.clone();
            changed.host = "other.example".into();
            futures::executor::block_on(service.save_profile(&changed)).unwrap();
        } else {
            std::fs::write(source.path(), b"changed").unwrap();
        }
        assert!(futures::executor::block_on(service.review_upload_commit(&id)).is_err());
        assert!(service.retry_transfer(&id).is_err());
    }
}

#[test]
fn remote_editor_rejects_changed_connection_before_read_or_save() {
    let profile = SshProfile::new("server", "server.example");
    let service = SshService::new(Arc::new(TerminalDriver), Arc::new(NoopStorage::default()));
    futures::executor::block_on(service.save_profile(&profile)).unwrap();
    let mut changed = profile.clone();
    changed.host = "other.example".into();
    futures::executor::block_on(service.save_profile(&changed)).unwrap();

    assert!(matches!(
        futures::executor::block_on(service.read_file_preview(&profile, "/readme.txt")),
        Err(DomainError::Forbidden(_))
    ));
    assert!(matches!(
        futures::executor::block_on(service.read_file_chunk(
            &profile,
            "/readme.txt",
            RemoteFileChunkPosition::Tail
        )),
        Err(DomainError::Forbidden(_))
    ));
    assert!(matches!(
        futures::executor::block_on(service.save_file(
            &profile,
            "/readme.txt",
            b"preview",
            b"draft"
        )),
        Err(DomainError::Forbidden(_))
    ));
}

#[test]
fn different_upload_retry_rejects_changed_source_or_host() {
    for change_host in [false, true] {
        let source = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(source.path(), b"original").unwrap();
        let profile = SshProfile::new("test", "server.example");
        let service = SshService::new(Arc::new(TerminalDriver), Arc::new(NoopStorage::default()));
        futures::executor::block_on(service.save_profile(&profile)).unwrap();
        let id = service
            .enqueue_upload(&profile, source.path(), "/target")
            .unwrap();
        service.transfers.begin(&id).unwrap();
        record_review_source(&service, &id, &profile, source.path());
        service.transfers.finish(
            &id,
            &Err(DomainError::SftpCommitUnknown("结果未知".into())),
            Vec::new(),
        );
        assert!(!futures::executor::block_on(service.review_upload_commit(&id)).unwrap());
        let retry = service.retry_transfer(&id).unwrap();
        if change_host {
            let mut changed = profile.clone();
            changed.host = "other.example".into();
            // 模拟其他进程修改已保存配置，避免本进程主动取消排队任务。
            futures::executor::block_on(service.storage.save_ssh_profile(&changed)).unwrap();
        } else {
            std::fs::write(source.path(), b"replacement").unwrap();
        }
        assert!(
            futures::executor::block_on(
                service.execute_transfer(&retry, OverwritePolicy::Overwrite)
            )
            .is_err()
        );
        assert_eq!(
            service
                .transfer_tasks()
                .iter()
                .find(|task| task.id == retry)
                .unwrap()
                .status,
            TransferStatus::Failed
        );
        assert!(service.retry_transfer(&retry).is_err());
    }
}

#[test]
fn unknown_records_survive_clear_until_explicit_local_removal() {
    let source = tempfile::NamedTempFile::new().unwrap();
    let profile = SshProfile::new("test", "server.example");
    let service = SshService::new(Arc::new(TerminalDriver), Arc::new(NoopStorage::default()));
    let id = service
        .enqueue_upload(&profile, source.path(), "/target")
        .unwrap();
    service.transfers.begin(&id).unwrap();
    service.transfers.finish(
        &id,
        &Err(DomainError::SftpCommitUnknown("结果未知".into())),
        Vec::new(),
    );
    service.clear_finished_transfers();
    assert_eq!(service.transfer_tasks().len(), 1);
    service.transfers.state.lock().tasks[0].commit_review = Some(SftpCommitReview::Checking);
    assert!(service.remove_unknown_transfer(&id).is_err());
    service.transfers.state.lock().tasks[0].commit_review = Some(SftpCommitReview::Required);
    service.remove_unknown_transfer(&id).unwrap();
    assert!(service.transfer_tasks().is_empty());
    assert!(service.remove_unknown_transfer(&id).is_err());
}

#[test]
fn unresolved_transfers_reserve_history_capacity() {
    let store = TransferStore::new();
    let profile_id = SshProfileId::new();
    for index in 0..MAX_TRANSFER_HISTORY {
        let id = store
            .enqueue(TransferTask::new(
                profile_id.clone(),
                TransferDirection::Upload,
                format!("/tmp/{index}"),
                format!("/remote/{index}"),
            ))
            .unwrap();
        store.begin(&id).unwrap();
        store.finish(
            &id,
            &Err(DomainError::SftpCommitUnknown("未知".into())),
            Vec::new(),
        );
    }
    assert!(
        store
            .enqueue(TransferTask::new(
                profile_id,
                TransferDirection::Upload,
                "/tmp/new",
                "/remote/new"
            ))
            .is_err()
    );
    assert_eq!(store.state.lock().tasks.len(), MAX_TRANSFER_HISTORY);
}

#[test]
fn transfer_store_enforces_queue_and_terminal_history_bounds() {
    let store = TransferStore::new();
    let profile_id = SshProfileId::new();
    for index in 0..MAX_TRANSFER_HISTORY + 10 {
        let id = store
            .enqueue(TransferTask::new(
                profile_id.clone(),
                TransferDirection::Upload,
                format!("/tmp/{index}"),
                format!("/remote/{index}"),
            ))
            .unwrap();
        let _ = store.begin(&id).unwrap();
        store.finish(&id, &Ok(()), Vec::new());
    }
    let state = store.state.lock();
    assert_eq!(
        state
            .tasks
            .iter()
            .filter(|task| task.status.is_terminal())
            .count(),
        MAX_TRANSFER_HISTORY
    );
}

#[test]
fn transfer_store_rejects_more_than_bounded_active_tasks() {
    let store = TransferStore::new();
    let profile_id = SshProfileId::new();
    for index in 0..MAX_QUEUED_TRANSFERS {
        store
            .enqueue(TransferTask::new(
                profile_id.clone(),
                TransferDirection::Download,
                format!("/tmp/{index}"),
                format!("/remote/{index}"),
            ))
            .unwrap();
    }
    let error = store
        .enqueue(TransferTask::new(
            profile_id,
            TransferDirection::Download,
            "/tmp/overflow",
            "/remote/overflow",
        ))
        .unwrap_err();
    assert!(error.message().contains("上限"));
}

#[test]
fn transfer_store_keeps_success_warnings_visible_in_history() {
    let store = TransferStore::new();
    let id = store
        .enqueue(TransferTask::new(
            SshProfileId::new(),
            TransferDirection::Upload,
            "/tmp/source",
            "/remote/target",
        ))
        .unwrap();
    store.begin(&id).unwrap();
    store.finish(
        &id,
        &Ok(()),
        vec!["远程文件已替换，但清理覆盖备份失败".into()],
    );

    let state = store.state.lock();
    let task = state.tasks.iter().find(|task| task.id == id).unwrap();
    assert_eq!(task.status, TransferStatus::Completed);
    assert_eq!(task.warnings.len(), 1);
    assert!(task.error.is_none());
}

#[test]
fn cancelled_running_transfer_finishes_as_cancelled() {
    let store = TransferStore::new();
    let id = store
        .enqueue(TransferTask::new(
            SshProfileId::new(),
            TransferDirection::Upload,
            "/tmp/source",
            "/remote/target",
        ))
        .unwrap();
    let (_, cancellation) = store.begin(&id).unwrap();
    cancellation.cancel();
    store.finish(
        &id,
        &Err(DomainError::Cancelled("传输已取消".into())),
        Vec::new(),
    );

    let state = store.state.lock();
    let task = state.tasks.iter().find(|task| task.id == id).unwrap();
    assert_eq!(task.status, TransferStatus::Cancelled);
}

#[test]
fn late_cancellation_preserves_success_and_independent_failure() {
    for (result, expected) in [
        (Ok(()), TransferStatus::Completed),
        (
            Err(DomainError::ConnectionFailed("连接中断".into())),
            TransferStatus::Failed,
        ),
    ] {
        let store = TransferStore::new();
        let id = store
            .enqueue(TransferTask::new(
                SshProfileId::new(),
                TransferDirection::Upload,
                "/tmp/source",
                "/remote/target",
            ))
            .unwrap();
        let (_, cancellation) = store.begin(&id).unwrap();
        cancellation.cancel();
        store.finish(&id, &result, Vec::new());
        let state = store.state.lock();
        let task = state.tasks.iter().find(|task| task.id == id).unwrap();
        assert_eq!(task.status, expected);
        assert_eq!(task.error.is_some(), expected == TransferStatus::Failed);
    }
}

#[test]
fn queued_transfer_is_cancelled_without_waiting_for_executor() {
    let store = TransferStore::new();
    let id = store
        .enqueue(TransferTask::new(
            SshProfileId::new(),
            TransferDirection::Download,
            "/tmp/target",
            "/remote/source",
        ))
        .unwrap();
    let mut state = store.state.lock();
    cancel_tasks(&mut state, std::slice::from_ref(&id));

    let task = state.tasks.iter().find(|task| task.id == id).unwrap();
    assert_eq!(task.status, TransferStatus::Cancelled);
    assert!(!state.cancellations.contains_key(&id));
}

#[test]
fn production_profile_allows_terminal_and_blocks_sftp_writes() {
    let mut profile = SshProfile::new("production", "server.example");
    profile.production = true;
    let service = SshService::new(Arc::new(TerminalDriver), Arc::new(NoopStorage::default()));
    let local_path = std::env::temp_dir().join("operlith-production-transfer-test-readme.txt");

    futures::executor::block_on(service.save_profile(&profile)).unwrap();
    let command = futures::executor::block_on(service.terminal_command(&profile.id, None)).unwrap();
    assert!(service.terminal_launch_is_current(&command));

    let preview =
        futures::executor::block_on(service.read_file_preview(&profile, "/readme.txt")).unwrap();
    assert_eq!(preview.bytes, b"preview");
    let chunk = futures::executor::block_on(service.read_file_chunk(
        &profile,
        "/readme.txt",
        RemoteFileChunkPosition::Tail,
    ))
    .unwrap();
    assert_eq!(chunk.bytes, b"preview");
    futures::executor::block_on(service.list_directory(&profile, "/")).unwrap();
    service
        .enqueue_download(&profile, "/readme.txt", &local_path)
        .unwrap();

    assert!(matches!(
        futures::executor::block_on(service.create_directory(&profile, "/new-directory")),
        Err(DomainError::Forbidden(message)) if message == READ_ONLY_MESSAGE
    ));
    assert!(matches!(
        futures::executor::block_on(service.save_file(
            &profile,
            "/readme.txt",
            b"preview",
            b"changed"
        )),
        Err(DomainError::Forbidden(message)) if message == READ_ONLY_MESSAGE
    ));
    assert!(matches!(
        futures::executor::block_on(service.rename(
            &profile,
            "/readme.txt",
            "/renamed.txt"
        )),
        Err(DomainError::Forbidden(message)) if message == READ_ONLY_MESSAGE
    ));
    assert!(matches!(
        futures::executor::block_on(service.remove(
            &profile,
            "/readme.txt",
            RemoteEntryKind::File
        )),
        Err(DomainError::Forbidden(message)) if message == READ_ONLY_MESSAGE
    ));
    assert!(matches!(
        service.enqueue_upload(
            &profile,
            &local_path,
            "/readme.txt"
        ),
        Err(DomainError::Forbidden(message)) if message == READ_ONLY_MESSAGE
    ));

    let mut writable_profile = profile.clone();
    writable_profile.production = false;
    let queued = service
        .enqueue_upload(&writable_profile, &local_path, "/readme.txt")
        .unwrap();
    assert!(matches!(
        futures::executor::block_on(service.execute_transfer(&queued, OverwritePolicy::Refuse)),
        Err(DomainError::Forbidden(message)) if message == READ_ONLY_MESSAGE
    ));
}

#[test]
fn terminal_generation_invalidates_command_before_pty_start() {
    let profile = SshProfile::new("server", "server.example");
    let service = SshService::new(Arc::new(TerminalDriver), Arc::new(NoopStorage::default()));
    futures::executor::block_on(service.save_profile(&profile)).unwrap();

    let command = futures::executor::block_on(service.terminal_command(&profile.id, None)).unwrap();
    assert!(service.terminal_launch_is_current(&command));
    service.block_terminal_launches(&profile.id);
    assert!(!service.terminal_launch_is_current(&command));
    assert!(matches!(
        futures::executor::block_on(service.terminal_command(&profile.id, None)),
        Err(DomainError::Forbidden(_))
    ));
}

#[test]
fn port_forward_command_is_independent_and_obeys_terminal_generation() {
    let mut profile = SshProfile::new("server", "server.example");
    profile.port_forwardings = vec![SshPortForward::Dynamic {
        bind_address: Some("127.0.0.1".into()),
        listen_port: 1080,
    }];
    let service = SshService::new(Arc::new(TerminalDriver), Arc::new(NoopStorage::default()));
    futures::executor::block_on(service.save_profile(&profile)).unwrap();

    let command = futures::executor::block_on(service.port_forward_command(&profile.id)).unwrap();
    assert_eq!(command.args.first().map(String::as_str), Some("-N"));
    assert!(service.terminal_launch_is_current(&command));

    service.block_terminal_launches(&profile.id);
    assert!(matches!(
        futures::executor::block_on(service.port_forward_command(&profile.id)),
        Err(DomainError::Forbidden(_))
    ));
}

#[test]
fn interactive_windows_terminal_evidence_promotes_auto_sftp_to_virtual_root() {
    let mut profile = SshProfile::new("windows", "jump.example.com");
    profile.origin = SshProfileOrigin::JumpServer;
    profile.username = "gateway#Administrator#asset-1".into();
    let service = SshService::new(Arc::new(TerminalDriver), Arc::new(NoopStorage::default()));

    let capabilities = service
        .remember_terminal_windows(&profile, RemoteShellKind::Cmd)
        .unwrap();

    assert_eq!(
        capabilities.operating_system,
        RemoteOperatingSystem::Windows
    );
    assert_eq!(capabilities.shell, RemoteShellKind::Cmd);
    assert_eq!(capabilities.sftp_namespace, SftpNamespaceKind::Virtual);
    assert_eq!(
        capabilities
            .sftp_canonical_path
            .as_ref()
            .unwrap()
            .canonical(),
        "/"
    );
    assert_eq!(
        super::remote::profile_for_capabilities(&profile, &capabilities).remote_platform,
        RemotePlatformPreference::Windows
    );
}

#[test]
fn production_diagnostic_uses_current_profile_and_fixed_operation() {
    let mut profile = SshProfile::new("production", "server.example");
    profile.production = true;
    let service = SshService::new(Arc::new(TerminalDriver), Arc::new(NoopStorage::default()));
    futures::executor::block_on(service.save_profile(&profile)).unwrap();

    let result = futures::executor::block_on(service.execute_diagnostic(
        &profile.id,
        &SshDiagnosticOperation::SystemOverview,
        DiagnosticCancellation::default(),
    ))
    .unwrap();
    assert_eq!(result.operation, "system_overview");
    assert_eq!(result.output, "ok");
}

#[test]
fn remote_editor_rejects_content_above_preview_bound() {
    let profile = SshProfile::new("server", "server.example");
    let service = SshService::new(Arc::new(TerminalDriver), Arc::new(NoopStorage::default()));
    futures::executor::block_on(service.save_profile(&profile)).unwrap();
    let oversized = vec![b'a'; MAX_REMOTE_FILE_PREVIEW_BYTES + 1];

    assert!(matches!(
        futures::executor::block_on(service.save_file(
            &profile,
            "/readme.txt",
            b"preview",
            &oversized
        )),
        Err(DomainError::InvalidConfig(message)) if message.contains("50 MiB")
    ));
}

#[test]
fn directory_download_is_queued_as_archive() {
    let profile = SshProfile::new("server", "server.example");
    let service = SshService::new(Arc::new(TerminalDriver), Arc::new(NoopStorage::default()));
    let local = std::env::temp_dir().join("operlith-directory-download-test.tar.gz");

    let id = service
        .enqueue_directory_download(&profile, "/srv/logs", &local)
        .unwrap();
    let task = service
        .transfer_tasks()
        .into_iter()
        .find(|task| task.id == id)
        .unwrap();
    assert_eq!(task.direction, TransferDirection::DownloadArchive);
}
