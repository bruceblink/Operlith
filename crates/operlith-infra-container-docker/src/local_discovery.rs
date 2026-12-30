//! 有界、只读的本机 Docker 环境发现。远程 context 不进入探测集合。

use std::{
    collections::HashSet,
    io::Read,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::Instant,
};

use operlith_domain::traits::LocalContainerEnvironment;

use super::*;

const OPERATION: &str = "发现本机容器环境";
const CLI_TIMEOUT: Duration = Duration::from_secs(1);
const PROBE_TIMEOUT: Duration = Duration::from_secs(2);
const MAX_CANDIDATES: usize = 6;
const MAX_CLI_BYTES: u64 = 4096;

#[derive(Debug)]
struct Candidate {
    profile: ContainerEndpointProfile,
    preferred: bool,
}

fn local_address(address: &str) -> bool {
    if address.len() > 2048 || address.chars().any(char::is_control) || address.contains(['?', '#'])
    {
        return false;
    }
    #[cfg(unix)]
    if let Some(path) = address.strip_prefix("unix://") {
        return Path::new(path).is_absolute();
    }
    #[cfg(windows)]
    if let Some(name) = address
        .to_ascii_lowercase()
        .strip_prefix("npipe:////./pipe/")
    {
        return !name.is_empty()
            && name
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'));
    }
    false
}

fn candidate(name: &str, address: String, preferred: bool) -> Option<Candidate> {
    if !local_address(&address) {
        return None;
    }
    let profile = ContainerEndpointProfile::new_docker(name, address);
    profile.validate().ok()?;
    Some(Candidate { profile, preferred })
}

#[cfg(unix)]
fn socket_candidate(name: &str, path: PathBuf) -> Option<Candidate> {
    candidate(name, format!("unix://{}", path.to_str()?), false)
}

fn known_candidates(home: Option<&Path>, runtime: Option<&Path>) -> Vec<Candidate> {
    let mut values = Vec::new();
    #[cfg(target_os = "macos")]
    if let Some(home) = home {
        values.extend(socket_candidate(
            "Docker Desktop",
            home.join(".docker/run/docker.sock"),
        ));
    }
    #[cfg(target_os = "linux")]
    {
        if let Some(home) = home {
            values.extend(socket_candidate(
                "Docker Desktop",
                home.join(".docker/desktop/docker.sock"),
            ));
        }
        if let Some(runtime) = runtime {
            values.extend(socket_candidate(
                "Docker Engine（用户）",
                runtime.join("docker.sock"),
            ));
        }
    }
    #[cfg(unix)]
    values.extend(candidate(
        "Docker Engine",
        "unix:///var/run/docker.sock".into(),
        false,
    ));
    #[cfg(windows)]
    {
        values.extend(candidate(
            "Docker Engine",
            "npipe:////./pipe/docker_engine".into(),
            false,
        ));
        values.extend(candidate(
            "Docker Desktop",
            "npipe:////./pipe/dockerDesktopLinuxEngine".into(),
            false,
        ));
    }
    let _ = (home, runtime);
    values
}

/// context inspect 只读取 Docker CLI 配置，不向 daemon 发请求，也不读取凭据文件。
fn current_context_address(cancellation: &ContainerOperationCancellation) -> Option<String> {
    let mut command = Command::new("docker");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = command
        .args([
            "context",
            "inspect",
            "--format",
            "{{.Endpoints.docker.Host}}",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let deadline = Instant::now() + CLI_TIMEOUT;
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => {
                let mut bytes = Vec::new();
                child
                    .stdout
                    .take()?
                    .take(MAX_CLI_BYTES + 1)
                    .read_to_end(&mut bytes)
                    .ok()?;
                if bytes.len() as u64 > MAX_CLI_BYTES {
                    return None;
                }
                return String::from_utf8(bytes).ok().map(|s| s.trim().to_owned());
            }
            Ok(Some(_)) => return None,
            _ if Instant::now() >= deadline || cancellation.load(Ordering::Acquire) => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
            _ => std::thread::sleep(Duration::from_millis(20)),
        }
    }
}

fn candidate_identity(address: &str) -> std::io::Result<String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::{FileTypeExt, MetadataExt};
        let path = address
            .strip_prefix("unix://")
            .ok_or(std::io::ErrorKind::InvalidInput)?;
        let metadata = std::fs::metadata(path)?;
        if !metadata.file_type().is_socket() {
            return Err(std::io::ErrorKind::InvalidInput.into());
        }
        Ok(format!("{}:{}", metadata.dev(), metadata.ino()))
    }
    #[cfg(windows)]
    {
        Ok(address.to_ascii_lowercase())
    }
}

fn selected_candidates(
    explicit: Option<String>,
    context: Option<String>,
    known: Vec<Candidate>,
) -> Vec<Candidate> {
    // 明确本机 DOCKER_HOST 用于当前进程（包括隔离测试）；不悄悄退回另一台 Engine。
    if let Some(explicit) = explicit.as_deref().filter(|address| local_address(address)) {
        return candidate("当前本机环境", explicit.to_owned(), true)
            .into_iter()
            .collect();
    }
    let mut values = Vec::new();
    if let Some(address) = context {
        let name = if address.contains("/.docker/run/docker.sock")
            || address.contains("/.docker/desktop/docker.sock")
            || address
                .to_ascii_lowercase()
                .contains("dockerdesktoplinuxengine")
        {
            "Docker Desktop"
        } else {
            "当前本机环境"
        };
        values.extend(candidate(name, address, true));
    }
    values.extend(known);
    values.truncate(MAX_CANDIDATES);
    values
}

fn probe_error(error: BollardError) -> DomainError {
    let direct = matches!(&error, BollardError::IOError { err } if err.kind() == std::io::ErrorKind::PermissionDenied);
    let mut cause: Option<&dyn std::error::Error> = Some(&error);
    let mut denied = direct;
    while let Some(current) = cause {
        denied |= current
            .downcast_ref::<std::io::Error>()
            .is_some_and(|io| io.kind() == std::io::ErrorKind::PermissionDenied);
        if denied {
            break;
        }
        cause = current.source();
    }
    if denied {
        return ContainerError::new(
            ContainerErrorCategory::PermissionDenied,
            OPERATION,
            "无法读取本机容器运行环境",
        )
        .into();
    }
    map_bollard_error(OPERATION, error)
}

async fn probe_candidates(
    candidates: Vec<Candidate>,
    cancellation: &ContainerOperationCancellation,
) -> Result<LocalContainerDiscovery> {
    if cancellation.load(Ordering::Acquire) {
        return Err(DomainError::Cancelled(OPERATION.into()));
    }
    let mut report = LocalContainerDiscovery::default();
    let mut seen = HashSet::new();
    for candidate in candidates {
        if cancellation.load(Ordering::Acquire) {
            return Err(DomainError::Cancelled(OPERATION.into()));
        }
        // 远程 URI 从未进入这里。用文件身份合并真正相同的 Unix socket。
        let identity = match candidate_identity(&candidate.profile.address) {
            Ok(identity) => identity,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied => {
                report.permission_denied += 1;
                continue;
            }
            Err(_) => {
                report.unavailable += 1;
                continue;
            }
        };
        if !seen.insert(identity) {
            continue;
        }
        let profile = candidate.profile;
        let result = tokio::select! {
            _ = async {
                while !cancellation.load(Ordering::Acquire) {
                    tokio::time::sleep(Duration::from_millis(25)).await;
                }
            } => return Err(DomainError::Cancelled(OPERATION.into())),
            result = tokio::time::timeout(PROBE_TIMEOUT, async {
                let docker = DockerDriver::connect(&profile)?
                    .negotiate_version().await
                    .map_err(probe_error)?;
                DockerDriver::test_connection_async(docker, profile.clone()).await
            }) => result,
        };
        match result {
            Ok(Ok(connection))
                if connection.server_version.is_some() && connection.api_version.is_some() =>
            {
                report.available.push(LocalContainerEnvironment {
                    profile,
                    connection,
                    preferred: candidate.preferred,
                });
            }
            Ok(Err(DomainError::Container(error)))
                if matches!(
                    error.category,
                    ContainerErrorCategory::PermissionDenied
                        | ContainerErrorCategory::Authentication
                ) =>
            {
                report.permission_denied += 1
            }
            _ => report.unavailable += 1,
        }
    }
    Ok(report)
}

pub(super) async fn discover(
    cancellation: ContainerOperationCancellation,
) -> Result<LocalContainerDiscovery> {
    smol::unblock(move || {
        if cancellation.load(Ordering::Acquire) {
            return Err(DomainError::Cancelled(OPERATION.into()));
        }
        let explicit = std::env::var("DOCKER_HOST").ok();
        let context = if explicit.as_deref().is_some_and(local_address) {
            None
        } else {
            current_context_address(&cancellation)
        };
        let home = std::env::var_os("HOME").map(PathBuf::from);
        let runtime = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from);
        let candidates = selected_candidates(
            explicit,
            context,
            known_candidates(home.as_deref(), runtime.as_deref()),
        );
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|_| runtime_error(OPERATION))?;
        runtime.block_on(probe_candidates(candidates, &cancellation))
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancelled_before_probe_and_io_permission_denial_are_distinct() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("运行时");
        let flag = Arc::new(std::sync::atomic::AtomicBool::new(true));
        assert!(matches!(
            runtime.block_on(probe_candidates(Vec::new(), &flag)),
            Err(DomainError::Cancelled(_))
        ));
        let error = probe_error(BollardError::IOError {
            err: std::io::ErrorKind::PermissionDenied.into(),
        });
        assert!(
            matches!(error, DomainError::Container(error) if error.category == ContainerErrorCategory::PermissionDenied)
        );
    }

    #[test]
    fn remote_contexts_and_environment_never_become_candidates() {
        for address in [
            "tcp://127.0.0.1:2375",
            "ssh://example.test",
            "https://example.test",
            "unix://relative.sock",
            "npipe:////host/pipe/docker_engine",
        ] {
            assert!(
                selected_candidates(Some(address.into()), Some(address.into()), Vec::new())
                    .is_empty()
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn direct_and_alias_sockets_share_identity_but_distinct_engines_do_not() {
        use std::os::unix::net::UnixListener;
        let dir = std::env::temp_dir().join(format!("operlith-discovery-{}", std::process::id()));
        std::fs::create_dir(&dir).expect("独立目录");
        let a = dir.join("a.sock");
        let b = dir.join("b.sock");
        let alias = dir.join("alias.sock");
        let one = UnixListener::bind(&a).expect("测试 socket A");
        let two = UnixListener::bind(&b).expect("测试 socket B");
        std::os::unix::fs::symlink(&a, &alias).expect("测试别名");
        let id =
            |p: &Path| candidate_identity(&format!("unix://{}", p.display())).expect("文件身份");
        assert_eq!(id(&a), id(&alias));
        assert_ne!(id(&a), id(&b));
        drop((one, two));
        std::fs::remove_dir_all(dir).expect("清理独立目录");
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn finder_style_home_path_discovery_does_not_require_system_alias_or_cli() {
        let paths = known_candidates(Some(Path::new("/test/home")), None);
        assert_eq!(
            paths[0].profile.address,
            "unix:///test/home/.docker/run/docker.sock"
        );
        let values = selected_candidates(None, None, paths);
        assert_eq!(values[0].profile.name, "Docker Desktop");
        assert!(!values[0].preferred);
    }

    #[cfg(unix)]
    #[test]
    fn a_configured_local_fixture_does_not_probe_other_engines() {
        let values = selected_candidates(
            Some("unix:///tmp/isolated.sock".into()),
            Some("unix:///var/run/docker.sock".into()),
            known_candidates(None, None),
        );
        assert_eq!(values.len(), 1);
        assert_eq!(values[0].profile.address, "unix:///tmp/isolated.sock");
        assert!(values[0].preferred && values[0].profile.read_only);
    }
}

#[cfg(all(test, unix))]
#[path = "local_discovery_socket_tests.rs"]
mod socket_tests;
