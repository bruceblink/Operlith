//! 使用独立 gRPC 测试服务核对取消时已发生的远端写入。

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use gpui_kit::{AppContext as _, Entity, Modifiers, TestAppContext, VisualTestContext, px, size};
use operlith_app::{ApiService, new_api_cancellation};
use operlith_domain::entities::{ApiParameter, ApiRequestSpec, ApiResponseStatus, GrpcRequestSpec};
use operlith_domain::error::DomainError;
use operlith_infra_api::{GrpcApiDriver, HttpApiDriver};
use operlith_infra_storage::RedbStorage;

use super::{ApiView, ApiViewCallbackCompletion, ApiViewCallbackKind, ApiWorkspaceLoadState};

fn endpoint() -> String {
    let port: u16 = std::env::var("OPERLITH_TEST_API_GRPC_CANCEL_PORT")
        .expect("缺少专属 gRPC 测试端口")
        .parse()
        .expect("gRPC 测试端口无效");
    assert!(port > 1024, "需要专属回环端口");
    format!("http://127.0.0.1:{port}")
}

fn request(endpoint: &str, message: &str) -> GrpcRequestSpec {
    let mut spec = GrpcRequestSpec::new(endpoint, "api.docker.Echo", "Unary");
    spec.metadata = vec![ApiParameter::new("x-request", "docker", false)];
    spec.message = serde_json::json!({"message": message}).to_string();
    spec.timeout_millis = 5_000;
    spec
}

// 控制请求经应用服务建立独立连接，不使用视图的取消句柄。
fn control(service: &ApiService, endpoint: &str, message: &str) -> String {
    let response = futures::executor::block_on(service.execute(
        &ApiRequestSpec::Grpc(request(endpoint, message)),
        &BTreeMap::new(),
        new_api_cancellation(),
    ))
    .expect("gRPC 控制请求失败");
    assert!(matches!(&response.status, ApiResponseStatus::Grpc { code } if code == "ok"));
    let body: serde_json::Value = serde_json::from_slice(&response.body).expect("解析控制响应");
    body["message"].as_str().expect("控制响应缺少消息").into()
}

fn click(visual: &mut VisualTestContext, selector: &'static str) {
    let bounds = visual.debug_bounds(selector).expect("API 控件应显示");
    visual.simulate_click(bounds.center(), Modifiers::default());
    visual.run_until_parked();
}

fn wait_for(visual: &mut VisualTestContext, mut ready: impl FnMut(&mut VisualTestContext) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        visual.run_until_parked();
        if ready(visual) {
            return;
        }
        assert!(Instant::now() < deadline, "等待 gRPC 测试状态超时");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn wait_for_old_callback(
    visual: &mut VisualTestContext,
    receiver: &async_channel::Receiver<ApiViewCallbackCompletion>,
    generation: u64,
) {
    wait_for(visual, |_| {
        while let Ok(callback) = receiver.try_recv() {
            if callback.kind == ApiViewCallbackKind::Request && callback.generation == generation {
                assert!(!callback.accepted, "已取消请求的回调必须被拒绝");
                return true;
            }
        }
        false
    });
}

fn reject_missing_method(service: &ApiService, endpoint: &str, initial: &str) -> String {
    let mut invalid = request(endpoint, "cancel-outcome:write");
    invalid.method = "Missing".into();
    let invalid_result = futures::executor::block_on(service.execute(
        &ApiRequestSpec::Grpc(invalid),
        &BTreeMap::new(),
        new_api_cancellation(),
    ));
    assert!(
        matches!(invalid_result, Err(DomainError::InvalidConfig(ref message))
            if message == "未找到 gRPC Method：Missing"),
        "错误方法应由真实描述符检查明确拒绝"
    );
    let after_invalid = control(service, endpoint, "cancel-outcome:status");
    assert!(after_invalid == initial, "错误方法不得触及测试写入状态");
    after_invalid
}

#[gpui_kit::test]
#[ignore = "需要启用取消结果测试的专属本机 gRPC 服务"]
fn grpc_cancel_reports_unknown_remote_outcome_on_live_service(cx: &mut TestAppContext) {
    let endpoint = endpoint();
    cx.executor().allow_parking();
    cx.update(gpui_kit::component::init);
    let directory = tempfile::tempdir().expect("创建临时 API 存储目录");
    let storage =
        RedbStorage::open_with_key(&directory.path().join("grpc-cancel.redb"), &[0x49; 32])
            .expect("打开临时 API 存储");
    let service = Arc::new(
        ApiService::new(
            Arc::new(HttpApiDriver::new().expect("创建 HTTP 驱动")),
            Arc::new(GrpcApiDriver::new().expect("创建 gRPC 驱动")),
            Arc::new(storage),
        )
        .expect("创建 API 服务"),
    );
    let initial = "attempts=0;applied=0;released=0";
    let before = control(&service, &endpoint, "cancel-outcome:status");
    assert!(before == initial, "需要全新的专属测试服务");
    let after_invalid = reject_missing_method(&service, &endpoint, initial);

    let mut view = None;
    let (_, visual) = cx.add_window_view(|window, cx| {
        let entity = cx.new(|cx| ApiView::with_service(service.clone(), window, cx));
        view = Some(entity.clone());
        gpui_kit::component::Root::new(entity, window, cx)
    });
    let view: Entity<ApiView> = view.expect("创建 API 视图");
    visual.simulate_resize(size(px(1024.0), px(768.0)));
    wait_for(visual, |visual| {
        visual.update(|_, cx| {
            matches!(
                view.read(cx).workspace_load_state,
                ApiWorkspaceLoadState::Loaded | ApiWorkspaceLoadState::Empty
            )
        })
    });
    click(visual, "api-protocol-grpc");
    view.update_in(visual, |view, window, cx| {
        view.grpc_endpoint
            .update(cx, |input, cx| input.set_value(&endpoint, window, cx));
        view.grpc_service.update(cx, |input, cx| {
            input.set_value("api.docker.Echo", window, cx)
        });
        view.grpc_method
            .update(cx, |input, cx| input.set_value("Unary", window, cx));
        view.grpc_metadata_name
            .update(cx, |input, cx| input.set_value("x-request", window, cx));
        view.grpc_metadata_value
            .update(cx, |input, cx| input.set_value("docker", window, cx));
        view.grpc_message.update(cx, |input, cx| {
            input.set_value(r#"{"message":"cancel-outcome:write"}"#, window, cx)
        });
    });
    visual.run_until_parked();
    click(visual, "api-send");
    wait_for(visual, |_| {
        control(&service, &endpoint, "cancel-outcome:status") == "attempts=1;applied=1;released=0"
    });
    let (generation, receiver, cancelled) = visual.update(|_, cx| {
        let view = view.read(cx);
        (
            view.request_generation,
            view.callback_completion_receiver.clone(),
            view.cancelled.clone(),
        )
    });
    let cancelled = cancelled.expect("请求应持有取消句柄");
    click(visual, "api-cancel");
    assert!(cancelled.load(Ordering::Relaxed));
    let notice = visual.update(|_, cx| view.read(cx).notice.clone());
    let at_cancel = control(&service, &endpoint, "cancel-outcome:status");
    assert!(
        at_cancel == "attempts=1;applied=1;released=0",
        "取消时写入已应用且响应尚未放行"
    );
    assert!(control(&service, &endpoint, "cancel-outcome:release") == "released");
    view.update_in(visual, |view, window, cx| {
        view.grpc_message.update(cx, |input, cx| {
            input.set_value(r#"{"message":"after-cancel"}"#, window, cx)
        });
    });
    visual.run_until_parked();
    click(visual, "api-send");
    wait_for(visual, |visual| {
        visual.update(|_, cx| view.read(cx).response.is_some())
    });
    let (current, current_notice) = visual.update(|_, cx| {
        let view = view.read(cx);
        (
            view.response.clone().expect("新请求响应"),
            view.notice.clone(),
        )
    });
    assert!(matches!(&current.status, ApiResponseStatus::Grpc { code } if code == "ok"));
    let body: serde_json::Value = serde_json::from_slice(&current.body).expect("解析新请求响应");
    assert!(
        body["message"]
            .as_str()
            .is_some_and(|message| message.contains("after-cancel"))
    );
    wait_for_old_callback(visual, &receiver, generation);
    let after_release = control(&service, &endpoint, "cancel-outcome:status");
    assert!(after_release == "attempts=1;applied=1;released=1");
    visual.update(|_, cx| {
        let view = view.read(cx);
        assert_eq!(view.response.as_ref(), Some(&current));
        assert_eq!(view.notice, current_notice);
    });
    assert_eq!(
        notice,
        Some((
            "已停止本地等待，服务端结果未知，请核对后决定是否重试".into(),
            false
        ))
    );
    println!(
        "grpc_cancel_counts before={before} after_invalid={after_invalid} at_cancel={at_cancel} after_release={after_release}"
    );
}
