use super::*;

#[test]
fn editor_rejects_changed_sftp_module_setting() {
    let profile = SshProfile::new("server", "server.example");
    let service = SshService::new(Arc::new(TerminalDriver), Arc::new(NoopStorage::default()));
    futures::executor::block_on(service.save_profile(&profile)).unwrap();
    let opened = futures::executor::block_on(service.editor_profile(&profile)).unwrap();
    futures::executor::block_on(service.save_module_settings(&SshModuleSettings {
        windows_sftp_compatibility: true,
    }))
    .unwrap();
    assert!(matches!(
        futures::executor::block_on(service.read_file_preview(&opened, "/readme.txt")),
        Err(DomainError::Forbidden(_))
    ));
    assert!(matches!(
        futures::executor::block_on(service.save_file(
            &opened,
            "/readme.txt",
            b"preview",
            b"draft"
        )),
        Err(DomainError::Forbidden(_))
    ));
}
