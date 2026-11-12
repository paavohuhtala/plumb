//! The control channel: a named pipe, `\\.\pipe\plumb-game-<process ID>`, carrying one JSON
//! request per line and one JSON reply per line. Several clients at once, each on its own thread.
//! Protocol: `docs/debugger.md#control-channel`.
//!
//! Only the user the game runs as (and the system) can open the pipe, only from this machine, and
//! the plugin creates the pipe's first instance itself, so no other process can claim the name
//! first. Requests are capped at [`MAX_LINE`] bytes and the clients at [`MAX_CLIENTS`]. The
//! `automation.control` setting turns the channel off ([`crate::settings`]).

use std::io::{BufRead, BufReader, Read, Write};
use std::sync::atomic::{AtomicUsize, Ordering};

use plumb_debugger_protocol::{DebugReply, DebugRequest, ErrorsRequest};
use serde::Deserialize;
use serde_json::{Value, json};
use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_PIPE_CONNECTED, GetLastError, HANDLE, INVALID_HANDLE_VALUE, LocalFree,
};
use windows_sys::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows_sys::Win32::Security::{
    GetTokenInformation, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER, TokenUser,
};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_FLAG_FIRST_PIPE_INSTANCE, FlushFileBuffers, PIPE_ACCESS_DUPLEX, ReadFile, WriteFile,
};
use windows_sys::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS,
    PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetCurrentProcessId, OpenProcessToken};

use crate::settings::{MAX_HISTORY, round_history};
use crate::{automation, capture, config, detour, errors, hooks, log, profile, testing};

const BUFFER: u32 = 64 * 1024;
/// The longest request line, in bytes.
const MAX_LINE: usize = 64 * 1024;
/// The most clients connected at once.
const MAX_CLIENTS: usize = 8;

static CLIENTS: AtomicUsize = AtomicUsize::new(0);

pub fn start() {
    if !config::get().automation.control {
        log::line(format_args!("control channel off"));
        return;
    }
    std::thread::spawn(serve);
}

/// The pipe's name for a game process.
pub fn pipe_name(process: u32) -> String {
    format!(r"\\.\pipe\plumb-game-{process}")
}

/// A security descriptor that gives the current user and the system full access and no one else
/// any. Lives as long as the process.
fn security_descriptor() -> Result<PSECURITY_DESCRIPTOR, String> {
    unsafe {
        let mut token = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return Err(format!("OpenProcessToken failed ({})", GetLastError()));
        }
        let mut buffer = [0u64; 64];
        let mut needed = 0;
        let ok = GetTokenInformation(
            token,
            TokenUser,
            buffer.as_mut_ptr().cast(),
            size_of_val(&buffer) as u32,
            &mut needed,
        );
        CloseHandle(token);
        if ok == 0 {
            return Err(format!("GetTokenInformation failed ({})", GetLastError()));
        }
        let user = &*(buffer.as_ptr() as *const TOKEN_USER);
        let mut sid_text = std::ptr::null_mut();
        if ConvertSidToStringSidW(user.User.Sid, &mut sid_text) == 0 {
            return Err(format!("ConvertSidToStringSid failed ({})", GetLastError()));
        }
        let length = (0..).take_while(|&i| *sid_text.add(i) != 0).count();
        let sid = String::from_utf16_lossy(std::slice::from_raw_parts(sid_text, length));
        LocalFree(sid_text.cast());
        let sddl: Vec<u16> = format!("D:P(A;;GA;;;SY)(A;;GA;;;{sid})")
            .encode_utf16()
            .chain([0])
            .collect();
        let mut descriptor = std::ptr::null_mut();
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl.as_ptr(),
            SDDL_REVISION_1,
            &mut descriptor,
            std::ptr::null_mut(),
        ) == 0
        {
            return Err(format!("ConvertStringSecurityDescriptor failed ({})", GetLastError()));
        }
        Ok(descriptor)
    }
}

fn serve() {
    profile::own_thread();
    let name: Vec<u16> = pipe_name(unsafe { GetCurrentProcessId() })
        .encode_utf16()
        .chain([0])
        .collect();
    let descriptor = match security_descriptor() {
        Ok(descriptor) => descriptor,
        Err(problem) => {
            log::line(format_args!("control channel unavailable: {problem}"));
            return;
        }
    };
    let attributes = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: descriptor,
        bInheritHandle: 0,
    };
    log::line(format_args!(
        "control channel {}",
        pipe_name(unsafe { GetCurrentProcessId() })
    ));
    let mut first = true;
    loop {
        let pipe = unsafe {
            CreateNamedPipeW(
                name.as_ptr(),
                PIPE_ACCESS_DUPLEX | if first { FILE_FLAG_FIRST_PIPE_INSTANCE } else { 0 },
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                PIPE_UNLIMITED_INSTANCES,
                BUFFER,
                BUFFER,
                0,
                &attributes,
            )
        };
        if pipe == INVALID_HANDLE_VALUE {
            log::line(format_args!(
                "control channel: CreateNamedPipe failed ({}){}",
                unsafe { GetLastError() },
                if first {
                    "; another process may hold the name"
                } else {
                    ""
                }
            ));
            return;
        }
        first = false;
        let connected = unsafe { ConnectNamedPipe(pipe, std::ptr::null_mut()) } != 0
            || unsafe { GetLastError() } == ERROR_PIPE_CONNECTED;
        if !connected {
            unsafe { CloseHandle(pipe) };
            continue;
        }
        if CLIENTS.fetch_add(1, Ordering::AcqRel) >= MAX_CLIENTS {
            CLIENTS.fetch_sub(1, Ordering::AcqRel);
            let reply = json!({ "ok": false, "error": format!("at most {MAX_CLIENTS} clients at once") });
            let _ = Pipe(pipe).write_all(format!("{reply}\n").as_bytes());
            unsafe {
                FlushFileBuffers(pipe);
                DisconnectNamedPipe(pipe);
                CloseHandle(pipe);
            }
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
            profile::release_thread();
            CLIENTS.fetch_sub(1, Ordering::AcqRel);
        });
    }
}

fn session(pipe: Pipe) {
    let mut writer = Pipe(pipe.0);
    let mut reader = BufReader::new(pipe);
    let mut line = Vec::new();
    loop {
        line.clear();
        match (&mut reader).take(MAX_LINE as u64 + 1).read_until(b'\n', &mut line) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        let too_long = line.len() > MAX_LINE;
        let reply = if too_long {
            json!({ "ok": false, "error": format!("requests are at most {MAX_LINE} bytes") })
        } else {
            match std::str::from_utf8(&line) {
                Ok(text) if text.trim().is_empty() => continue,
                Ok(text) => handle(text),
                Err(_) => json!({ "ok": false, "error": "bad request: not UTF-8" }),
            }
        };
        let mut text = reply.to_string();
        text.push('\n');
        if writer.write_all(text.as_bytes()).is_err() {
            break;
        }
        unsafe { FlushFileBuffers(writer.0) };
        if too_long {
            break;
        }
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
    /// Writes the next frame as a PNG into the capture folder, as `name` (made safe) or a name of
    /// the plugin's.
    Screenshot {
        #[serde(default)]
        name: Option<String>,
    },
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
    /// The VM errors the plugin kept, from `since` on, with each one's stack and recent history.
    Errors(ErrorsRequest),
    /// Sets how many nodes of history the plugin keeps per thread.
    Debug(DebugRequest),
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
            "panics": detour::panics(),
        })),
        Request::State => automation::state().map(|state| serde_json::to_value(state).unwrap_or(Value::Null)),
        Request::Cheat { line } => automation::cheat(&line).map(|()| Value::Null),
        Request::Post { kind, data1, data2 } => automation::post(kind, data1, data2).map(|()| Value::Null),
        Request::Screenshot { name } => capture::screenshot(name.as_deref())
            .map(|(width, height, path)| json!({ "width": width, "height": height, "path": path })),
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
        Request::Errors(request) => {
            let store = errors::STORE.lock().unwrap_or_else(|e| e.into_inner());
            let reply = store.reply(request.since, request.limit as usize, request.history as usize);
            drop(store);
            Ok(serde_json::to_value(reply).unwrap_or(Value::Null))
        }
        Request::Debug(DebugRequest { history }) => {
            let entries = round_history((history as u32).min(MAX_HISTORY));
            automation::on_main_thread(move || hooks::HISTORY.configure(entries)).map(|()| {
                serde_json::to_value(DebugReply {
                    history: entries as u16,
                })
                .unwrap_or(Value::Null)
            })
        }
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
