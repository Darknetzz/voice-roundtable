//! The engine inside the Android app: what `Native.kt` calls. The messages are those of `docs/phone.md`.
//!
//! Each function catches its panics, which jni turns into an exception: one that crossed into Java would end the app.

use anyhow::{Context, Result};
use jni::objects::{JByteArray, JClass, JObject, JString};
use jni::refs::Global;
use jni::sys::jboolean;
use jni::{Env, EnvUnowned, JValue, JavaVM, jni_mangle, jni_sig, jni_str};
use roundtable::config::{self, Config};
use roundtable::door::own::{Copies, Own, Session};
use roundtable::line::Message;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, PoisonError};

/// The one engine of the app, and its screen while there is one.
struct Running {
    own: Own,
    screen: Option<Session>,
}

static RUNNING: Mutex<Option<Running>> = Mutex::new(None);

fn running() -> MutexGuard<'static, Option<Running>> {
    RUNNING.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Run `work` and give its answer, or throw what went wrong as a `RuntimeException`.
fn entered<'a, T: Default + 'a>(
    env: &mut EnvUnowned<'a>,
    work: impl FnOnce(&mut Env<'a>) -> jni::errors::Result<Result<T>>,
) -> T {
    env.with_env(|env| match work(env)? {
        Ok(done) => Ok(done),
        Err(error) => {
            env.throw_new(jni_str!("java/lang/RuntimeException"), jni::strings::JNIString::from(format!("{error:#}")))?;
            Ok::<_, jni::errors::Error>(T::default())
        }
    })
    .resolve::<jni::errors::ThrowRuntimeExAndDefault>()
}

/// Give a key by its name, or take it back with none. It is kept in memory alone.
#[jni_mangle("org.roste.roundtable.Native")]
pub extern "system" fn hand<'a>(mut env: EnvUnowned<'a>, _: JClass<'a>, name: JString<'a>, secret: JString<'a>) {
    entered(&mut env, |env| {
        let name = name.try_to_string(env)?;
        let secret = if secret.is_null() { None } else { Some(secret.try_to_string(env)?) };
        config::hand(&name, secret);
        Ok(Ok(()))
    })
}

/// Start the engine on what is in `folder`. Started already, nothing happens.
#[jni_mangle("org.roste.roundtable.Native")]
pub extern "system" fn start<'a>(mut env: EnvUnowned<'a>, _: JClass<'a>, folder: JString<'a>) {
    entered(&mut env, |env| {
        let folder = PathBuf::from(folder.try_to_string(env)?);
        let mut running = running();
        if running.is_some() {
            return Ok(Ok(()));
        }
        Ok(Config::load_own(folder).map(|config| *running = Some(Running { own: Own::start(config), screen: None })))
    })
}

/// Begin a session with the screen, `out` being told each message. One before it ends.
#[jni_mangle("org.roste.roundtable.Native")]
pub extern "system" fn connect<'a>(mut env: EnvUnowned<'a>, _: JClass<'a>, out: JObject<'a>) {
    entered(&mut env, |env| {
        let (vm, out) = (env.get_java_vm()?, env.new_global_ref(&out)?);
        let mut running = running();
        let Some(running) = running.as_mut() else { return Ok(Err(anyhow::anyhow!("not started"))) };
        running.screen = None;
        running.screen = Some(running.own.connect(move |message| {
            // A screen that fails is no reason to stop the engine's thread.
            let _ = told(&vm, &out, message);
        }));
        Ok(Ok(()))
    })
}

fn told(vm: &JavaVM, out: &Global<JObject<'static>>, message: Message) -> jni::errors::Result<()> {
    vm.attach_current_thread(|env| {
        let done = match message {
            Message::Text(text) => {
                let text = env.new_string(text)?;
                env.call_method(out, jni_str!("text"), jni_sig!("(Ljava/lang/String;)V"), &[JValue::Object(&text)])
            }
            Message::Bytes(bytes) => {
                let bytes = env.byte_array_from_slice(&bytes)?;
                env.call_method(out, jni_str!("bytes"), jni_sig!("([B)V"), &[JValue::Object(&bytes)])
            }
        };
        if done.is_err() {
            env.exception_clear();
        }
        done.map(drop)
    })
}

/// The screen is gone. What goes on in the conversations goes on.
#[jni_mangle("org.roste.roundtable.Native")]
pub extern "system" fn disconnect<'a>(mut env: EnvUnowned<'a>, _: JClass<'a>) {
    entered(&mut env, |_| {
        if let Some(running) = running().as_mut() {
            running.screen = None;
        }
        Ok(Ok(()))
    })
}

fn take(message: Message) -> Result<()> {
    let running = running();
    running.as_ref().and_then(|running| running.screen.as_ref()).context("not connected")?.take(message);
    Ok(())
}

#[jni_mangle("org.roste.roundtable.Native")]
pub extern "system" fn text<'a>(mut env: EnvUnowned<'a>, _: JClass<'a>, text: JString<'a>) {
    entered(&mut env, |env| Ok(take(Message::Text(text.try_to_string(env)?))))
}

#[jni_mangle("org.roste.roundtable.Native")]
pub extern "system" fn bytes<'a>(mut env: EnvUnowned<'a>, _: JClass<'a>, bytes: JByteArray<'a>) {
    entered(&mut env, |env| Ok(take(Message::Bytes(env.convert_byte_array(bytes)?))))
}

/// Taken out of the lock: a backup takes a while, and the screen goes on meanwhile.
fn copies() -> Result<Copies> {
    Ok(running().as_ref().context("not started")?.own.copies())
}

/// Write everything but the keys into a zip file at `path`.
#[jni_mangle("org.roste.roundtable.Native")]
pub extern "system" fn backup<'a>(mut env: EnvUnowned<'a>, _: JClass<'a>, path: JString<'a>) {
    entered(&mut env, |env| {
        let path = PathBuf::from(path.try_to_string(env)?);
        Ok(copies().and_then(|copies| copies.backup(&path)))
    })
}

/// Add what the zip file at `path` has that is not here. Says in a line what came.
#[jni_mangle("org.roste.roundtable.Native")]
pub extern "system" fn restore<'a>(mut env: EnvUnowned<'a>, _: JClass<'a>, path: JString<'a>) -> JString<'a> {
    entered(&mut env, |env| {
        let path = PathBuf::from(path.try_to_string(env)?);
        Ok(match copies().and_then(|copies| copies.restore(&path)) {
            Ok(line) => Ok(env.new_string(line)?),
            Err(e) => Err(e),
        })
    })
}

/// Whether anything goes on, such as a reply: the app is worth keeping alive for it.
#[jni_mangle("org.roste.roundtable.Native")]
pub extern "system" fn busy<'a>(mut env: EnvUnowned<'a>, _: JClass<'a>) -> jboolean {
    entered(&mut env, |_| Ok(Ok(running().as_ref().is_some_and(|running| running.own.busy()))))
}
