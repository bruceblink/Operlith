//! 将真实驱动的冲突结果暂缓交给视图，供测试在回执前切换挂载。

use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, AtomicU8, Ordering},
};
use std::task::{Poll, Waker};

use async_trait::async_trait;
use operlith_domain::entities::{
    ObjectCapabilities, ObjectDownloadRequest, ObjectListCursor, ObjectListQuery, ObjectMetadata,
    ObjectPage, ObjectStorageAccountId, ObjectStorageAccountSnapshot, ObjectStorageMount,
    ObjectTextPreview, ObjectUploadRequest, OverwritePolicy,
};
use operlith_domain::error::{ObjectStorageErrorCategory, ObjectStorageResult};
use operlith_domain::traits::ObjectStorageDriver;
use operlith_infra_object_storage::ObjectStorageInfra;

#[derive(Default)]
pub(super) struct Gate {
    pub(super) result: AtomicU8,
    released: AtomicBool,
    waker: Mutex<Option<Waker>>,
}

impl Gate {
    pub(super) fn release(&self) {
        self.released.store(true, Ordering::Release);
        if let Some(waker) = self.waker.lock().expect("唤醒锁").take() {
            waker.wake();
        }
    }

    async fn wait(&self) {
        std::future::poll_fn(|cx| {
            if self.released.load(Ordering::Acquire) {
                return Poll::Ready(());
            }
            *self.waker.lock().expect("唤醒锁") = Some(cx.waker().clone());
            if self.released.load(Ordering::Acquire) {
                Poll::Ready(())
            } else {
                Poll::Pending
            }
        })
        .await;
    }
}

pub(super) struct DelayedConflict {
    pub(super) real: Arc<ObjectStorageInfra>,
    pub(super) gate: Arc<Gate>,
}

#[async_trait]
impl ObjectStorageDriver for DelayedConflict {
    async fn capabilities(
        &self,
        a: &ObjectStorageAccountSnapshot,
        m: &ObjectStorageMount,
    ) -> ObjectStorageResult<ObjectCapabilities> {
        self.real.capabilities(a, m).await
    }
    async fn list_page(
        &self,
        a: &ObjectStorageAccountSnapshot,
        m: &ObjectStorageMount,
        q: &ObjectListQuery,
        c: Option<&ObjectListCursor>,
        g: u64,
    ) -> ObjectStorageResult<ObjectPage> {
        self.real.list_page(a, m, q, c, g).await
    }
    async fn stat(
        &self,
        a: &ObjectStorageAccountSnapshot,
        m: &ObjectStorageMount,
        key: &str,
    ) -> ObjectStorageResult<ObjectMetadata> {
        self.real.stat(a, m, key).await
    }
    async fn read_text_preview(
        &self,
        a: &ObjectStorageAccountSnapshot,
        m: &ObjectStorageMount,
        key: &str,
    ) -> ObjectStorageResult<ObjectTextPreview> {
        self.real.read_text_preview(a, m, key).await
    }
    async fn upload(&self, request: ObjectUploadRequest) -> ObjectStorageResult<()> {
        let hold = request.overwrite == OverwritePolicy::Refuse;
        let result = self.real.upload(request).await;
        if hold {
            let conflict = matches!(&result, Err(error) if error.category == ObjectStorageErrorCategory::Conflict);
            self.gate
                .result
                .store(if conflict { 1 } else { 2 }, Ordering::Release);
            if conflict {
                self.gate.wait().await;
            }
        }
        result
    }
    async fn download(&self, request: ObjectDownloadRequest) -> ObjectStorageResult<()> {
        self.real.download(request).await
    }
    async fn delete(
        &self,
        a: &ObjectStorageAccountSnapshot,
        m: &ObjectStorageMount,
        key: &str,
    ) -> ObjectStorageResult<()> {
        self.real.delete(a, m, key).await
    }
    async fn invalidate_account(
        &self,
        id: &ObjectStorageAccountId,
        revision: u64,
    ) -> ObjectStorageResult<()> {
        self.real.invalidate_account(id, revision).await
    }
    async fn shutdown(&self) -> ObjectStorageResult<()> {
        self.real.shutdown().await
    }
}
