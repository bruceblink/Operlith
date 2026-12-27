//! 验证本地描述文件的迟到结果不会写入其他请求。

use super::super::*;
use super::GrpcImportKind;
use gpui_kit::{TestAppContext, VisualTestContext};
use operlith_domain::entities::{ApiRequestRecord, GrpcRequestSpec};

type ImportResult = std::result::Result<Option<ApiGrpcDescriptor>, String>;

fn add_view(cx: &mut TestAppContext) -> (Entity<ApiView>, &mut VisualTestContext) {
    cx.update(gpui_kit::component::init);
    let mut entity = None;
    let (_, visual) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| ApiView::new(window, cx));
        entity = Some(view.clone());
        gpui_kit::component::Root::new(view, window, cx)
    });
    let view = entity.expect("API 视图应创建");
    visual.update(|_, cx| {
        view.update(cx, |view, cx| view.set_protocol(ApiProtocol::Grpc, cx));
    });
    (view, visual)
}

fn start_import(
    visual: &mut VisualTestContext,
    view: &Entity<ApiView>,
    kind: GrpcImportKind,
) -> async_channel::Sender<ImportResult> {
    let (sender, receiver) = async_channel::bounded(1);
    visual.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.spawn_grpc_import(window, cx, kind, async move {
                receiver.recv().await.map_err(|error| error.to_string())?
            });
        });
    });
    visual.run_until_parked();
    sender
}

fn request(name: &str) -> ApiRequestRecord {
    ApiRequestRecord::new_grpc(
        name,
        GrpcRequestSpec::new("http://localhost", "api.Test", "Unary"),
    )
}

fn select_request(
    visual: &mut VisualTestContext,
    view: &Entity<ApiView>,
    request: &ApiRequestRecord,
) {
    visual.update(|window, cx| {
        view.update(cx, |view, cx| {
            context::apply_request_to_view(view, request, window, cx);
        });
    });
    visual.run_until_parked();
}

#[gpui_kit::test]
fn late_descriptor_cannot_replace_the_selected_request(cx: &mut TestAppContext) {
    let (view, visual) = add_view(cx);
    let old = start_import(visual, &view, GrpcImportKind::DescriptorSet);
    select_request(visual, &view, &request("请求 B"));
    let current = start_import(visual, &view, GrpcImportKind::ProtoSource);
    old.try_send(Ok(Some(ApiGrpcDescriptor::FileDescriptorSet {
        bytes: vec![1],
    })))
    .expect("释放旧导入");
    visual.run_until_parked();
    visual.update(|_, cx| {
        let view = view.read(cx);
        assert!(matches!(
            view.grpc_descriptor,
            ApiGrpcDescriptor::Reflection
        ));
        assert!(view.importing, "旧导入不能结束新导入");
        assert!(view.notice.is_none(), "旧导入不能显示成功提示");
    });
    current
        .try_send(Ok(Some(ApiGrpcDescriptor::FileDescriptorSet {
            bytes: vec![2],
        })))
        .expect("释放当前导入");
    visual.run_until_parked();
    visual.update(|_, cx| {
        let view = view.read(cx);
        assert!(matches!(&view.grpc_descriptor, ApiGrpcDescriptor::FileDescriptorSet { bytes } if bytes == &[2]));
        assert!(!view.importing);
    });
}

#[gpui_kit::test]
fn late_proto_error_does_not_reach_a_request_reopened_after_cancel(cx: &mut TestAppContext) {
    let (view, visual) = add_view(cx);
    let request_a = request("请求 A");
    select_request(visual, &view, &request_a);
    let old = start_import(visual, &view, GrpcImportKind::ProtoSource);
    visual.update(|_, cx| view.update(cx, |view, cx| view.cancel(cx)));
    select_request(visual, &view, &request("请求 B"));
    select_request(visual, &view, &request_a);
    visual.update(|_, cx| {
        view.update(cx, |view, cx| {
            view.notice = Some(("当前草稿".into(), false));
            cx.notify();
        });
    });
    old.try_send(Err("旧文件错误".into())).expect("释放旧错误");
    visual.run_until_parked();
    visual.update(|_, cx| {
        let view = view.read(cx);
        assert_eq!(view.notice, Some(("当前草稿".into(), false)));
        assert!(!view.importing);
    });
}

#[gpui_kit::test]
fn protocol_switch_preserves_the_new_import_until_it_finishes(cx: &mut TestAppContext) {
    let (view, visual) = add_view(cx);
    let old = start_import(visual, &view, GrpcImportKind::DescriptorSet);
    visual.update(|_, cx| {
        view.update(cx, |view, cx| {
            view.set_protocol(ApiProtocol::Http, cx);
            view.set_protocol(ApiProtocol::Grpc, cx);
        });
    });
    let current = start_import(visual, &view, GrpcImportKind::ProtoSource);
    old.try_send(Ok(None)).expect("释放旧文件选择");
    visual.run_until_parked();
    visual.update(|_, cx| {
        let view = view.read(cx);
        assert!(view.importing, "旧文件选择取消不能结束新导入");
        assert!(view.notice.is_none());
    });
    current
        .try_send(Err("当前文件错误".into()))
        .expect("释放当前导入");
    visual.run_until_parked();
    visual.update(|_, cx| {
        let view = view.read(cx);
        assert!(!view.importing);
        assert_eq!(
            view.notice,
            Some((".proto 编译失败：当前文件错误".into(), true))
        );
    });
}
