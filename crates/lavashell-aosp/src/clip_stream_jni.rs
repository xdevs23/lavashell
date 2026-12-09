// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]
use crate::host_jni::object_of;
use jni::objects::JObject;
use jni::refs::Global;
use jni::signature::MethodSignature;
use jni::strings::JNIStr;
use jni::{Env, JValue, JValueOwned, JavaVM, jni_sig, jni_str};
use lavashell_aosp_host::StreamCopy;
use lavashell_error_chain::message_chain;
use std::mem;
use std::os::fd::{AsRawFd, OwnedFd};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};

const PARCEL_FILE_DESCRIPTOR: &JNIStr = jni_str!("android/os/ParcelFileDescriptor");
const AUTO_CLOSE_OUTPUT_STREAM: &JNIStr =
    jni_str!("android/os/ParcelFileDescriptor$AutoCloseOutputStream");
const CANCELLATION_SIGNAL: &JNIStr = jni_str!("android/os/CancellationSignal");
const FILE_UTILS: &JNIStr = jni_str!("android/os/FileUtils");
const CANCELLABLE_COPY: MethodSignature<'static, 'static> = jni_sig!(
    "(Ljava/io/InputStream;Ljava/io/OutputStream;Landroid/os/CancellationSignal;Ljava/util/concurrent/Executor;Landroid/os/FileUtils$ProgressListener;)J"
);

pub(crate) struct StreamCopies {
    vm: JavaVM,
    running: Mutex<Vec<RunningCopy>>,
}

struct RunningCopy {
    ends: Arc<CopyEnds>,
    thread: JoinHandle<()>,
}

enum Cancellation {
    Requested,
    NotRequested,
}

struct CopyEnds {
    asset: Global<JObject<'static>>,
    destination: Global<JObject<'static>>,
    cancellation: Global<JObject<'static>>,
}

impl StreamCopies {
    pub(crate) fn new(vm: JavaVM) -> Self {
        Self {
            vm,
            running: Mutex::new(Vec::new()),
        }
    }

    pub(crate) fn start(&self, asset: Global<JObject<'static>>, into: OwnedFd) -> StreamCopy {
        let prepared = (self.vm).attach_current_thread(|env| CopyEnds::open(env, asset, &into));
        drop(into);
        let ends = match prepared {
            Ok(ends) => Arc::new(ends),
            Err(failure) => {
                log::warn!("{}", message_chain(StreamCopyFailure::Prepare(failure)));
                return StreamCopy::NoStream;
            }
        };
        let vm = self.vm.clone();
        let copied = Arc::clone(&ends);
        let spawned = (thread::Builder::new().name("clip stream".to_owned()))
            .spawn(move || copy_on_this_thread(&vm, &copied));
        match spawned {
            Ok(thread) => {
                let mut running = self.running.lock().unwrap_or_else(PoisonError::into_inner);
                join_finished(&mut running);
                running.push(RunningCopy { ends, thread });
                StreamCopy::Started
            }
            Err(source) => {
                log::warn!("{}", message_chain(StreamCopyFailure::Start(source)));
                if let Err(failure) = (self.vm).attach_current_thread(|env| ends.cancel(env)) {
                    log::warn!("{}", message_chain(StreamCopyFailure::Release(failure)));
                }
                StreamCopy::NoStream
            }
        }
    }
}

impl Drop for StreamCopies {
    fn drop(&mut self) {
        let running = mem::take(
            self.running
                .get_mut()
                .unwrap_or_else(PoisonError::into_inner),
        );
        let cancelled = (self.vm).attach_current_thread(|env| {
            jni::errors::Result::Ok(
                (running.into_iter())
                    .filter_map(|copy| copy.cancel(env))
                    .collect::<Vec<_>>(),
            )
        });
        match cancelled {
            Ok(cancelled) => cancelled.into_iter().for_each(join_copy),
            Err(failure) => log::warn!("{}", message_chain(StreamCopyFailure::Cancel(failure))),
        }
    }
}

impl RunningCopy {
    fn cancel(self, env: &mut Env<'_>) -> Option<JoinHandle<()>> {
        if self.thread.is_finished() {
            return Some(self.thread);
        }
        match self.ends.cancel(env) {
            Ok(()) => Some(self.thread),
            Err(failure) => {
                log::warn!("{}", message_chain(StreamCopyFailure::Cancel(failure)));
                None
            }
        }
    }
}

fn join_finished(running: &mut Vec<RunningCopy>) {
    (running.extract_if(.., |copy| copy.thread.is_finished()))
        .for_each(|copy| join_copy(copy.thread));
}

fn join_copy(copy: JoinHandle<()>) {
    if copy.join().is_err() {
        log::warn!("the thread that copied a stream of the clip panicked");
    }
}

fn copy_on_this_thread(vm: &JavaVM, ends: &CopyEnds) {
    let copied = vm.attach_current_thread(|env| {
        ends.copy(env)
            .or_else(|failure| match ends.cancellation(env)? {
                Cancellation::Requested => {
                    log::debug!("the copy of a stream of the clip was cancelled");
                    Ok(())
                }
                Cancellation::NotRequested => Err(failure),
            })
    });
    if let Err(failure) = copied {
        log::warn!("{}", message_chain(StreamCopyFailure::Copy(failure)));
    }
}

impl CopyEnds {
    fn open(
        env: &mut Env<'_>,
        asset: Global<JObject<'static>>,
        into: &OwnedFd,
    ) -> jni::errors::Result<Self> {
        let created = caught(env, |env| {
            let cancellation = env.new_object(CANCELLATION_SIGNAL, jni_sig!("()V"), &[])?;
            let cancellation = env.new_global_ref(cancellation)?;
            let destination = (env.call_static_method(
                PARCEL_FILE_DESCRIPTOR,
                jni_str!("fromFd"),
                jni_sig!("(I)Landroid/os/ParcelFileDescriptor;"),
                &[JValue::Int(into.as_raw_fd())],
            ))
            .and_then(JValueOwned::l)?;
            let destination = (env.new_global_ref(&destination))
                .or_else(|failure| closing(env, &destination, |_| Err(failure)))?;
            Ok((cancellation, destination))
        });
        match created {
            Ok((cancellation, destination)) => Ok(Self {
                asset,
                destination,
                cancellation,
            }),
            Err(failure) => closing(env, asset.as_obj(), |_| Err(failure)),
        }
    }

    fn copy(&self, env: &mut Env<'_>) -> jni::errors::Result<()> {
        let input = caught(env, |env| {
            object_of(
                env,
                self.asset.as_obj(),
                jni_str!("createInputStream"),
                jni_sig!("()Ljava/io/FileInputStream;"),
            )
        });
        match input {
            Ok(input) => closing(env, &input, |env| self.write(env, &input)),
            Err(failure) => closing(env, self.asset.as_obj(), |_| Err(failure)),
        }
    }

    fn write(&self, env: &mut Env<'_>, input: &JObject<'_>) -> jni::errors::Result<()> {
        let output = caught(env, |env| {
            env.new_object(
                AUTO_CLOSE_OUTPUT_STREAM,
                jni_sig!("(Landroid/os/ParcelFileDescriptor;)V"),
                &[JValue::Object(self.destination.as_obj())],
            )
        });
        match output {
            Ok(output) => closing(env, &output, |env| {
                caught(env, |env| {
                    (env.call_static_method(
                        FILE_UTILS,
                        jni_str!("copy"),
                        CANCELLABLE_COPY,
                        &[
                            JValue::Object(input),
                            JValue::Object(&output),
                            JValue::Object(self.cancellation.as_obj()),
                            JValue::Object(&JObject::null()),
                            JValue::Object(&JObject::null()),
                        ],
                    ))
                    .and_then(JValueOwned::j)
                    .map(|copied| log::debug!("copied {copied} bytes of a stream of the clip"))
                })
            }),
            Err(failure) => closing(env, self.destination.as_obj(), |_| Err(failure)),
        }
    }

    fn cancel(&self, env: &mut Env<'_>) -> jni::errors::Result<()> {
        let signalled = caught(env, |env| {
            (env.call_method(
                self.cancellation.as_obj(),
                jni_str!("cancel"),
                jni_sig!("()V"),
                &[],
            ))
            .and_then(JValueOwned::v)
        });
        let asset_closed = close(env, self.asset.as_obj());
        let destination_closed = close(env, self.destination.as_obj());
        signalled.and(asset_closed).and(destination_closed)
    }

    fn cancellation(&self, env: &mut Env<'_>) -> jni::errors::Result<Cancellation> {
        let cancelled = caught(env, |env| {
            (env.call_method(
                self.cancellation.as_obj(),
                jni_str!("isCanceled"),
                jni_sig!("()Z"),
                &[],
            ))
            .and_then(JValueOwned::z)
        })?;
        Ok(if cancelled {
            Cancellation::Requested
        } else {
            Cancellation::NotRequested
        })
    }
}

fn closing<'local, T>(
    env: &mut Env<'local>,
    closed: &JObject<'_>,
    run: impl FnOnce(&mut Env<'local>) -> jni::errors::Result<T>,
) -> jni::errors::Result<T> {
    let ran = run(env);
    let closed = close(env, closed);
    ran.and_then(|value| closed.map(|()| value))
}

fn close(env: &mut Env<'_>, closed: &JObject<'_>) -> jni::errors::Result<()> {
    caught(env, |env| {
        (env.call_method(closed, jni_str!("close"), jni_sig!("()V"), &[])).and_then(JValueOwned::v)
    })
}

fn caught<'local, T>(
    env: &mut Env<'local>,
    call: impl FnOnce(&mut Env<'local>) -> jni::errors::Result<T>,
) -> jni::errors::Result<T> {
    call(env).or_else(|failure| {
        env.exception_catch()?;
        Err(failure)
    })
}

#[derive(Debug, thiserror::Error)]
enum StreamCopyFailure {
    #[error("cannot prepare the copy of a stream of the clip, so the app receives no stream")]
    Prepare(#[source] jni::errors::Error),
    #[error("cannot start the thread that copies a stream of the clip")]
    Start(#[source] std::io::Error),
    #[error("cannot copy a stream of the clip, so the app receives only part of it")]
    Copy(#[source] jni::errors::Error),
    #[error("cannot cancel the copy of a stream of the clip, so its thread ends with its stream")]
    Cancel(#[source] jni::errors::Error),
    #[error("cannot close the stream of the clip whose copy did not start")]
    Release(#[source] jni::errors::Error),
}
