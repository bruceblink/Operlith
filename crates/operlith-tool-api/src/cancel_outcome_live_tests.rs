//! 在独立 HTTP 测试服务中核对取消后的未知结果提示与旧回调。

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use gpui_kit::{AppContext as _, Entity, Modifiers, TestAppContext, VisualTestContext, px, size};
use operlith_app::ApiService;
use operlith_domain::entities::ApiResponseStatus;
use operlith_infra_api::{GrpcApiDriver, HttpApiDriver};
use operlith_infra_storage::RedbStorage;

use super::{ApiView, ApiViewCallbackKind, ApiWorkspaceLoadState};

const MARKER: &str = "operlith-cancel-outcome";

fn address() -> SocketAddr {
    let port: u16 = std::env::var("OPERLITH_TEST_API_CANCEL_PORT")
        .expect("缺少专属 HTTP 测试端口")
        .parse()
        .expect("HTTP 测试端口无效");
    assert!(port > 1024, "需要专属回环端口");
    SocketAddr::from(([127, 0, 0, 1], port))
}

// 独立连接只访问固定测试路由，不输出响应正文。
fn fixture_request(address: SocketAddr, release: bool) -> serde_json::Value {
    let mut stream = TcpStream::connect_timeout(&address, Duration::from_secs(2))
        .expect("连接专属 HTTP 测试服务");
    stream
        .set_read_timeout(Some(Duration::from_secs(2)))
        .expect("读取超时");
    stream
        .set_write_timeout(Some(Duration::from_secs(2)))
        .expect("写入超时");
    let request = if release {
        format!(
            "POST /cancel-outcome/release HTTP/1.1\r\nHost: {address}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{MARKER}",
            MARKER.len()
        )
    } else {
        format!(
            "GET /cancel-outcome/status HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\n\r\n"
        )
    };
    stream
        .write_all(request.as_bytes())
        .expect("发送测试控制请求");
    let mut response = String::new();
    stream
        .take(4096)
        .read_to_string(&mut response)
        .expect("读取测试控制响应");
    let (headers, body) = response.split_once("\r\n\r\n").expect("测试响应格式");
    assert!(headers.starts_with("HTTP/1.1 200 "), "专属测试路由不可用");
    serde_json::from_str(body).expect("解析测试状态")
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
        assert!(Instant::now() < deadline, "等待 API 测试状态超时");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn wait_for_old_callback(
    visual: &mut VisualTestContext,
    receiver: &async_channel::Receiver<super::ApiViewCallbackCompletion>,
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

#[gpui_kit::test]
#[ignore = "需要启用取消结果路由的专属本机 HTTP 测试服务"]
fn http_cancel_reports_unknown_remote_outcome_on_live_service(cx: &mut TestAppContext) {
    let address = address();
    let initial = fixture_request(address, false);
    assert!(
        initial["fixture"] == MARKER && initial["received"] == 0 && initial["finished"] == false,
        "需要全新的专属测试服务"
    );
    cx.executor().allow_parking();
    cx.update(gpui_kit::component::init);
    let directory = tempfile::tempdir().expect("创建临时 API 存储目录");
    let storage = RedbStorage::open_with_key(&directory.path().join("cancel.redb"), &[0x49; 32])
        .expect("打开临时 API 存储");
    let service = Arc::new(
        ApiService::new(
            Arc::new(HttpApiDriver::new().expect("创建 HTTP 驱动")),
            Arc::new(GrpcApiDriver::new().expect("创建 gRPC 驱动")),
            Arc::new(storage),
        )
        .expect("创建 API 服务"),
    );
    let mut view = None;
    let (_, visual) = cx.add_window_view(|window, cx| {
        let entity = cx.new(|cx| ApiView::with_service(service, window, cx));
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
    view.update_in(visual, |view, window, cx| {
        view.http_method
            .update(cx, |input, cx| input.set_value("POST", window, cx));
        view.http_url.update(cx, |input, cx| {
            input.set_value(format!("http://{address}/cancel-outcome"), window, cx)
        });
        view.http_body
            .update(cx, |input, cx| input.set_value(MARKER, window, cx));
    });
    visual.run_until_parked();
    click(visual, "api-send");
    wait_for(visual, |_| {
        let status = fixture_request(address, false);
        status["received"] == 1 && status["finished"] == false
    });
    let (generation, receiver, cancelled) = visual.update(|_, cx| {
        let state = view.read(cx);
        (
            state.request_generation,
            state.callback_completion_receiver.clone(),
            state.cancelled.clone(),
        )
    });
    let cancelled = cancelled.expect("请求应持有取消句柄");
    click(visual, "api-cancel");
    assert!(cancelled.load(Ordering::Relaxed));
    let notice = visual.update(|_, cx| view.read(cx).notice.clone());
    let pending = fixture_request(address, false);
    assert!(
        pending["received"] == 1 && pending["finished"] == false,
        "取消时服务端已接收且尚未返回"
    );
    let released = fixture_request(address, true);
    assert!(released["released"] == true, "放行旧请求");

    view.update_in(visual, |view, window, cx| {
        view.http_method
            .update(cx, |input, cx| input.set_value("GET", window, cx));
        view.http_url.update(cx, |input, cx| {
            input.set_value(format!("http://{address}/json"), window, cx)
        });
        view.http_body
            .update(cx, |input, cx| input.set_value("", window, cx));
    });
    visual.run_until_parked();
    click(visual, "api-send");
    wait_for(visual, |visual| {
        visual.update(|_, cx| view.read(cx).response.is_some())
    });
    let current = visual
        .update(|_, cx| view.read(cx).response.clone())
        .expect("新请求响应");
    assert_eq!(current.status, ApiResponseStatus::Http { code: 200 });
    let body: serde_json::Value = serde_json::from_slice(&current.body).expect("解析新请求响应");
    assert!(body["service"] == "operlith-api-http-test");
    let current_notice = visual.update(|_, cx| view.read(cx).notice.clone());
    wait_for_old_callback(visual, &receiver, generation);
    wait_for(visual, |_| {
        fixture_request(address, false)["finished"] == true
    });
    let final_status = fixture_request(address, false);
    assert!(final_status["received"] == 1, "服务端只接收一次合成写入");
    visual.update(|_, cx| {
        let state = view.read(cx);
        assert_eq!(state.response.as_ref(), Some(&current));
        assert_eq!(state.notice, current_notice);
    });
    assert_eq!(
        notice,
        Some((
            "已停止本地等待，服务端结果未知，请核对后决定是否重试".into(),
            false
        ))
    );
}
