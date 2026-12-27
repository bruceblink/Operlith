use super::grpc_proto::{self, GrpcImportKind};
use super::*;

impl ApiView {
    /// 读取有界的本地 FileDescriptorSet，供 gRPC 发现和请求执行共同使用。
    pub(crate) fn import_grpc_descriptor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.import_grpc_source(window, cx, GrpcImportKind::DescriptorSet);
    }

    /// 编译有界的本地 `.proto` 文件，供 gRPC 发现和请求执行共同使用。
    pub(crate) fn import_grpc_proto(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.import_grpc_source(window, cx, GrpcImportKind::ProtoSource);
    }

    fn import_grpc_source(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        kind: GrpcImportKind,
    ) {
        if self.protocol != ApiProtocol::Grpc
            || self.saving
            || self.importing
            || self.loading
            || self.grpc_discovering
        {
            return;
        }
        self.spawn_grpc_import(window, cx, kind, async move {
            async {
                let handle = match kind {
                    GrpcImportKind::DescriptorSet => {
                        rfd::AsyncFileDialog::new()
                            .set_title("选择 gRPC DescriptorSet 文件")
                            .add_filter("Protobuf FileDescriptorSet", &["bin", "fds", "desc"])
                            .add_filter("所有文件", &["*"])
                            .pick_file()
                            .await
                    }
                    GrpcImportKind::ProtoSource => {
                        rfd::AsyncFileDialog::new()
                            .set_title("选择 gRPC .proto 源文件")
                            .add_filter("Protobuf 源文件（.proto）", &["proto"])
                            .add_filter("所有文件", &["*"])
                            .pick_file()
                            .await
                    }
                };
                let Some(handle) = handle else {
                    return Ok(None);
                };
                let path = handle.path().to_path_buf();
                let descriptor =
                    operlith_app::run_blocking(move || grpc_proto::load_grpc_import(kind, &path))
                        .await
                        .map_err(|error| format!("读取 gRPC 描述文件失败：{error}"))?;
                Ok(Some(descriptor))
            }
            .await
        });
    }

    /// 在后台读取描述文件，完成后将结果交还当前工作区。
    pub(super) fn spawn_grpc_import(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        kind: GrpcImportKind,
        task: impl std::future::Future<Output = std::result::Result<Option<ApiGrpcDescriptor>, String>>
        + 'static,
    ) {
        let token = Arc::new(());
        self.grpc_import_token = Some(token.clone());
        self.importing = true;
        self.notice = None;
        cx.notify();
        cx.spawn_in(window, async move |this, async_cx| {
            let outcome = task.await;

            let _ = this.update_in(async_cx, |view, _, cx| {
                if !view
                    .grpc_import_token
                    .as_ref()
                    .is_some_and(|current| Arc::ptr_eq(current, &token))
                {
                    return;
                }
                view.grpc_import_token = None;
                view.importing = false;
                match outcome {
                    Ok(None) => {}
                    Ok(Some(descriptor)) => {
                        let bytes = match &descriptor {
                            ApiGrpcDescriptor::FileDescriptorSet { bytes } => bytes.len(),
                            ApiGrpcDescriptor::Reflection => 0,
                        };
                        view.grpc_descriptor = descriptor;
                        view.grpc_services.clear();
                        view.notice = Some((kind.success_message(bytes), false));
                    }
                    Err(error) => {
                        view.notice = Some((kind.failure_message(error), true));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// 切换或取消后丢弃旧结果。已开始的本地编译仍可自行结束。
    pub(super) fn invalidate_grpc_import_context(&mut self) {
        if self.grpc_import_token.take().is_some() {
            self.importing = false;
        }
    }
}

#[cfg(test)]
#[path = "grpc_import_tests.rs"]
mod tests;
