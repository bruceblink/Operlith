//! 第二引擎只允许使用本轮私有 Lima 目录中的固定 socket 和同一 C0 容器配置。

use super::*;

impl Fixture {
    /// 详情被拒绝时只对已核验的完整 ID 执行暂停，供真实事件触发回读。
    pub(in super::super) fn pause_for_detail_denial(&mut self) {
        self.restore_pause = true;
        let output = self.docker(&["pause", &self.id]).expect("暂停专属容器失败");
        assert!(output.status.success(), "暂停专属容器失败");
    }

    pub(in super::super) fn from_second_env() -> Self {
        let raw = std::env::var("OPERLITH_TEST_SECOND_DOCKER_SOCKET").expect("需要第二专属 socket");
        let socket = Path::new(&raw);
        let relative = raw
            .strip_prefix("/private/tmp/")
            .expect("第二 socket 路径无效");
        let parts: Vec<_> = relative.split('/').collect();
        assert!(
            parts.len() == 5
                && parts[0].strip_prefix("ol08vm.").is_some_and(|suffix| {
                    !suffix.is_empty() && suffix.bytes().all(|b| b.is_ascii_alphanumeric())
                })
                && parts[1..] == ["lima", "engine-b", "sock", "docker.sock"],
            "必须使用本轮 Lima 专属 socket"
        );
        let root = Path::new("/private/tmp").join(parts[0]);
        let root_meta = fs::symlink_metadata(&root).expect("检查 Lima 私有目录");
        let home = std::env::var_os("HOME").expect("缺少 HOME");
        assert!(
            root_meta.is_dir() && root_meta.uid() == fs::metadata(home).expect("检查所有者").uid()
        );
        assert_eq!(root_meta.permissions().mode() & 0o777, 0o700);
        assert_eq!(socket.canonicalize().expect("规范化第二 socket"), socket);
        let meta = fs::symlink_metadata(socket).expect("检查第二 socket");
        assert!(meta.file_type().is_socket() && meta.uid() == root_meta.uid());
        assert_eq!(meta.permissions().mode() & 0o077, 0, "第二 socket 必须私有");

        let id = std::env::var("OPERLITH_TEST_SECOND_STREAM_ID").expect("需要第二专属容器 ID");
        assert!(
            id.len() == 64
                && id
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        );
        let fixture = Self {
            id,
            restore_pause: false,
            socket: format!("unix://{}", socket.display()),
        };
        // 复用 A 的名称、标签、镜像、网络和挂载检查。
        fixture.started_at();
        fixture
    }

    pub(in super::super) fn engine_id(&self) -> String {
        let output = Command::new("docker")
            .env_remove("DOCKER_HOST")
            .env_remove("DOCKER_CONTEXT")
            .env_remove("DOCKER_TLS_VERIFY")
            .env_remove("DOCKER_CERT_PATH")
            .args(["--host", &self.socket, "info", "--format", "{{.ID}}"])
            .output()
            .expect("读取专属引擎身份");
        assert!(output.status.success(), "读取专属引擎身份失败");
        let id = std::str::from_utf8(&output.stdout)
            .expect("引擎身份格式无效")
            .trim();
        assert!(!id.is_empty(), "引擎身份为空");
        id.to_owned()
    }
}
