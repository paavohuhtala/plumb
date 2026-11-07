//! The control channel: a named pipe, `\\.\pipe\plumb-game-<process ID>`, carrying one JSON
//! request per line and one JSON reply per line. Several clients at once, each on its own thread;
//! local clients only.
//! Protocol: `docs/debugger.md#control-channel`.

use std::io::{BufRead, BufReader, Read, Write};

use serde::Deserialize;
use serde_json::{Value, json};
use windows_sys::Win32::Foundation::{CloseHandle, ERROR_PIPE_CONNECTED, GetLastError, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::{FlushFileBuffers, PIPE_ACCESS_DUPLEX, ReadFile, WriteFile};
use windows_sys::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS,
    PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
};
use windows_sys::Win32::System::Threading::GetCurrentProcessId;

use crate::{automation, capture, log, profile, testing};

const BUFFER: u32 = 64 * 1024;

pub fn start() {
    std::thread::spawn(serve);
}

/// The pipe's name for a game process.
pub fn pipe_name(process: u32) -> String {
    format!(r"\\.\pipe\plumb-game-{process}")
}

fn serve() {
    profile::own_thread();
    let name: Vec<u16> = pipe_name(unsafe { GetCurrentProcessId() })
        .encode_utf16()
        .chain([0])
        .collect();
    log::line(format_args!(
        "control channel {}",
        pipe_name(unsafe { GetCurrentProcessId() })
    ));
    loop {
        let pipe = unsafe {
            CreateNamedPipeW(
                name.as_ptr(),
                PIPE_ACCESS_DUPLEX,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                PIPE_UNLIMITED_INSTANCES,
                BUFFER,
                BUFFER,
                0,
                std::ptr::null(),
            )
        };
        if pipe == INVALID_HANDLE_VALUE {
            log::line(format_args!("control channel: CreateNamedPipe failed ({})", unsafe {
                GetLastError()
            }));
            return;
        }
        let connected = unsafe { ConnectNamedPipe(pipe, std::ptr::null_mut()) } != 0
            || unsafe { GetLastError() } == ERROR_PIPE_CONNECTED;
        if !connected {
            unsafe { CloseHandle(pipe) };
            continue;
        }
        // Each client gets its own thread, so a screenshot can be taken while `plumb game run`
        // is still connected.
        let pipe = pipe as usize;
        std::thread::spawn(move || {
            profile::own_thread();
            let pipe = pipe as HANDLE;
            session(Pipe(pipe));
            unsafe {
                DisconnectNamedPipe(pipe);
                CloseHandle(pipe);
            }
        });
    }
}

fn session(pipe: Pipe) {
    let mut writer = Pipe(pipe.0);
    for line in BufReader::new(pipe).lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        let reply = handle(&line);
        let mut text = reply.to_string();
        text.push('\n');
        if writer.write_all(text.as_bytes()).is_err() {
            break;
        }
        unsafe { FlushFileBuffers(writer.0) };
    }
}

#[derive(Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
enum Request {
    /// The plugin's version and the game's process ID.
    Ping,
    /// The game state, lot mode, pause and speed.
    State,
    /// Runs one cheat console line.
    Cheat { line: String },
    /// Posts a framework message.
    Post {
        #[serde(rename = "type")]
        kind: u32,
        #[serde(default)]
        data1: u32,
        #[serde(default)]
        data2: u32,
    },
    /// Writes the next frame to `path` as a PNG.
    Screenshot { path: String },
    /// The lot's objects, with the GUID of each object's definition.
    Objects,
    /// Runs a tree to completion on an object and reports its exit, checks and any VM error.
    RunTest {
        tree: u16,
        /// The object to run on; without it, the first object with `guid`, or the first object.
        #[serde(default)]
        me: Option<u16>,
        #[serde(default)]
        guid: Option<u32>,
        #[serde(default)]
        args: Vec<u16>,
    },
    /// Pushes a tree onto an object's thread, to run with the clock as a timed test.
    PushTest {
        tree: u16,
        /// The frame kind to push with (1, a call, by default).
        #[serde(default)]
        kind: Option<u32>,
        #[serde(default)]
        me: Option<u16>,
        #[serde(default)]
        guid: Option<u32>,
        #[serde(default)]
        args: Vec<u16>,
    },
    /// The timed test's progress; once it is over, its outcome. `abort` ends it now.
    TimedStatus {
        #[serde(default)]
        abort: bool,
    },
    /// The load profile so far, with the `files` files the game spent most time opening and reading.
    Profile {
        #[serde(default = "default_profile_files")]
        files: usize,
    },
}

fn default_profile_files() -> usize {
    200
}

fn handle(line: &str) -> Value {
    let request: Request = match serde_json::from_str(line) {
        Ok(request) => request,
        Err(error) => return json!({ "ok": false, "error": format!("bad request: {error}") }),
    };
    let result = match request {
        Request::Ping => Ok(json!({
            "version": env!("CARGO_PKG_VERSION"),
            "process": unsafe { GetCurrentProcessId() },
        })),
        Request::State => automation::state().map(|state| serde_json::to_value(state).unwrap_or(Value::Null)),
        Request::Cheat { line } => automation::cheat(&line).map(|()| Value::Null),
        Request::Post { kind, data1, data2 } => automation::post(kind, data1, data2).map(|()| Value::Null),
        Request::Screenshot { path } => capture::screenshot(std::path::Path::new(&path))
            .map(|(width, height)| json!({ "width": width, "height": height })),
        Request::Objects => automation::on_main_thread(testing::objects)
            .and_then(|found| found)
            .map(|objects| json!({ "objects": objects })),
        Request::RunTest { tree, me, guid, args } => {
            let words = words(&args);
            automation::on_main_thread(move || testing::run(tree, me, guid, words))
                .and_then(|outcome| outcome)
                .map(|outcome| serde_json::to_value(outcome).unwrap_or(Value::Null))
        }
        Request::PushTest {
            tree,
            kind,
            me,
            guid,
            args,
        } => {
            let words = words(&args);
            automation::on_main_thread(move || testing::push(tree, kind.unwrap_or(1), me, guid, words))
                .and_then(|me| me)
                .map(|me| json!({ "me": me }))
        }
        Request::Profile { files } => profile::report(files),
        Request::TimedStatus { abort } => automation::on_main_thread(move || testing::timed_status(abort))
            .and_then(|status| status)
            .map(|status| serde_json::to_value(status).unwrap_or(Value::Null)),
    };
    match result {
        Ok(Value::Object(mut fields)) => {
            fields.insert("ok".into(), Value::Bool(true));
            Value::Object(fields)
        }
        Ok(_) => json!({ "ok": true }),
        Err(error) => json!({ "ok": false, "error": error }),
    }
}

/// A tree's arguments as the 8-word block the engine reads.
fn words(args: &[u16]) -> [u16; 8] {
    let mut words = [0u16; 8];
    for (word, value) in words.iter_mut().zip(args) {
        *word = *value;
    }
    words
}

/// A pipe handle as a byte stream; the server owns and closes the handle.
struct Pipe(HANDLE);

unsafe impl Send for Pipe {}

impl Read for Pipe {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        let mut read = 0;
        let ok = unsafe {
            ReadFile(
                self.0,
                buffer.as_mut_ptr(),
                buffer.len() as u32,
                &mut read,
                std::ptr::null_mut(),
            )
        };
        if ok == 0 {
            return Ok(0);
        }
        Ok(read as usize)
    }
}

impl Write for Pipe {
    fn write(&mut self, buffer: &[u8]) -> std::io::Result<usize> {
        let mut written = 0;
        let ok = unsafe {
            WriteFile(
                self.0,
                buffer.as_ptr(),
                buffer.len() as u32,
                &mut written,
                std::ptr::null_mut(),
            )
        };
        if ok == 0 {
            return Err(std::io::Error::last_os_error());
        }
        Ok(written as usize)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
