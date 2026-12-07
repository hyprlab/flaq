//! The bridge between GPUI's executor and the network: requests and the
//! socket run on a Tokio runtime of their own, and views await the result.

use std::future::Future;
use std::sync::OnceLock;

use tokio::runtime::Runtime;

fn runtime() -> &'static Runtime {
    static RUNTIME: OnceLock<Runtime> = OnceLock::new();
    RUNTIME.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("flaq-io")
            .enable_all()
            .build()
            .expect("the I/O runtime starts")
    })
}

/// Runs `fut` on the I/O runtime; the returned future resolves on any executor.
pub fn io<F>(fut: F) -> impl Future<Output = F::Output>
where
    F: Future + Send + 'static,
    F::Output: Send + 'static,
{
    let handle = runtime().spawn(fut);
    async move { handle.await.expect("an I/O task panicked") }
}

/// Runs `fut` on the I/O runtime and forgets it.
pub fn spawn<F>(fut: F)
where
    F: Future<Output = ()> + Send + 'static,
{
    runtime().spawn(fut);
}

/// Runs `f` here, inside the I/O runtime, for what must be made in one (a
/// call's video source starts a task of its own).
pub fn within<T>(f: impl FnOnce() -> T) -> T {
    let _inside = runtime().enter();
    f()
}
