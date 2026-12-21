// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Background and hardware task spawning for the shell. Work runs on the
//! background executor (native) or foreground executor (wasm, where
//! WebHID futures are not Send); completion always lands in one entity
//! update that clears the hardware-busy gate before the done callback.

use super::*;

impl GlacierShell {
    pub(super) fn run_background_task<T, F, D>(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        work: F,
        done: D,
    ) where
        T: Send + 'static,
        F: FnOnce() -> T + Send + 'static,
        D: FnOnce(&mut Self, T, &mut Window, &mut Context<Self>) + 'static,
    {
        let task = cx.background_executor().spawn(async move { work() });
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            let _ = this.update_in(cx, |this, window, cx| {
                done(this, result, window, cx);
                cx.notify();
            });
        })
        .detach();
    }

    #[cfg(not(target_family = "wasm"))]
    pub(super) fn run_hardware_task<T, Fut, F, D>(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
        work: F,
        done: D,
    ) where
        T: Send + 'static,
        Fut: std::future::Future<Output = T> + Send + 'static,
        F: FnOnce() -> Fut + Send + 'static,
        D: FnOnce(&mut Self, T, &mut Window, &mut Context<Self>) + 'static,
    {
        let _ = self.spawn_hardware_task(cx, work, done);
    }

    #[cfg(target_family = "wasm")]
    pub(super) fn run_hardware_task<T, Fut, F, D>(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
        work: F,
        done: D,
    ) where
        T: 'static,
        Fut: std::future::Future<Output = T> + 'static,
        F: FnOnce() -> Fut + 'static,
        D: FnOnce(&mut Self, T, &mut Window, &mut Context<Self>) + 'static,
    {
        let _ = self.spawn_hardware_task(cx, work, done);
    }

    pub(super) fn spawn_background_task<T, F, D>(
        &mut self,
        cx: &mut Context<Self>,
        work: F,
        done: D,
    ) where
        T: Send + 'static,
        F: FnOnce() -> T + Send + 'static,
        D: FnOnce(&mut Self, T, &mut Window, &mut Context<Self>) + 'static,
    {
        let task = cx.background_executor().spawn(async move { work() });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            // One entity update: never reacquire the App inside an update.
            let _ = this.update_in(cx, |this, window, cx| {
                done(this, result, window, cx);
                cx.notify();
            });
        })
        .detach();
    }

    #[cfg(not(target_family = "wasm"))]
    pub(super) fn spawn_background_task_async<T, Fut, F, D>(
        &mut self,
        cx: &mut Context<Self>,
        work: F,
        done: D,
    ) where
        T: Send + 'static,
        Fut: std::future::Future<Output = T> + Send + 'static,
        F: FnOnce() -> Fut + Send + 'static,
        D: FnOnce(&mut Self, T, &mut Window, &mut Context<Self>) + 'static,
    {
        let task = cx.background_executor().spawn(async move { work().await });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update_in(cx, |this, window, cx| {
                done(this, result, window, cx);
                cx.notify();
            });
        })
        .detach();
    }

    #[cfg(target_family = "wasm")]
    pub(super) fn spawn_background_task_async<T, Fut, F, D>(
        &mut self,
        cx: &mut Context<Self>,
        work: F,
        done: D,
    ) where
        T: 'static,
        Fut: std::future::Future<Output = T> + 'static,
        F: FnOnce() -> Fut + 'static,
        D: FnOnce(&mut Self, T, &mut Window, &mut Context<Self>) + 'static,
    {
        cx.spawn(async move |this, cx| {
            let result = work().await;
            let _ = this.update_in(cx, |this, window, cx| {
                done(this, result, window, cx);
                cx.notify();
            });
        })
        .detach();
    }

    #[cfg(not(target_family = "wasm"))]
    pub(super) fn spawn_hardware_task<T, Fut, F, D>(
        &mut self,
        cx: &mut Context<Self>,
        work: F,
        done: D,
    ) -> bool
    where
        T: Send + 'static,
        Fut: std::future::Future<Output = T> + Send + 'static,
        F: FnOnce() -> Fut + Send + 'static,
        D: FnOnce(&mut Self, T, &mut Window, &mut Context<Self>) + 'static,
    {
        if self.hardware_busy {
            return false;
        }
        self.hardware_busy = true;
        let task = cx.background_executor().spawn(async move { work().await });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.hardware_busy = false;
                done(this, result, window, cx);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
        true
    }

    // WebHID futures are not Send, so browser hardware work runs on the
    // foreground executor instead of the background one.
    #[cfg(target_family = "wasm")]
    pub(super) fn spawn_hardware_task<T, Fut, F, D>(
        &mut self,
        cx: &mut Context<Self>,
        work: F,
        done: D,
    ) -> bool
    where
        T: 'static,
        Fut: std::future::Future<Output = T> + 'static,
        F: FnOnce() -> Fut + 'static,
        D: FnOnce(&mut Self, T, &mut Window, &mut Context<Self>) + 'static,
    {
        if self.hardware_busy {
            return false;
        }
        self.hardware_busy = true;
        cx.spawn(async move |this, cx| {
            let result = work().await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.hardware_busy = false;
                done(this, result, window, cx);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
        true
    }
}
