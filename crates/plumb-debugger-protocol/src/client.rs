//! A blocking client for the plugin's control pipe.

use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Write};

use serde_json::Value;

use crate::{PIPE_PREFIX, Request};

const PIPE_DIR: &str = r"\\.\pipe\";

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("no game with the debugger plugin is running")]
    NoGame,
    #[error("no game with process ID {0} has the debugger plugin")]
    NoSuchGame(u32),
    #[error("the control channel: {0}")]
    Io(#[from] std::io::Error),
    #[error("the game closed the control channel")]
    Closed,
    #[error("the game's reply isn't what was asked for: {0}")]
    Reply(#[from] serde_json::Error),
    #[error("the game refused the request: {0}")]
    Refused(String),
}

/// The control pipes of the running games, by pipe name.
pub fn running_pipes() -> std::io::Result<Vec<String>> {
    let mut names: Vec<String> = std::fs::read_dir(PIPE_DIR)?
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .filter(|name| name.starts_with(PIPE_PREFIX))
        .collect();
    names.sort();
    Ok(names)
}

/// A connection to one game's control channel.
pub struct Client {
    reader: BufReader<File>,
    writer: File,
}

impl Client {
    /// Connects to the game with this process ID, or to the first game found.
    pub fn connect(process: Option<u32>) -> Result<Client, Error> {
        let name = match process {
            Some(process) => {
                let name = format!("{PIPE_PREFIX}{process}");
                if !running_pipes()?.contains(&name) {
                    return Err(Error::NoSuchGame(process));
                }
                name
            }
            None => running_pipes()?.into_iter().next().ok_or(Error::NoGame)?,
        };
        Client::open(&format!("{PIPE_DIR}{name}"))
    }

    /// Connects to a pipe by its full path.
    pub fn open(path: &str) -> Result<Client, Error> {
        let file = OpenOptions::new().read(true).write(true).open(path)?;
        Ok(Client {
            reader: BufReader::new(file.try_clone()?),
            writer: file,
        })
    }

    /// Sends a request and reads its reply, whatever its length.
    pub fn request<R: Request>(&mut self, request: &R) -> Result<R::Reply, Error> {
        self.writer.write_all(encode(request).as_bytes())?;
        let mut line = String::new();
        if self.reader.read_line(&mut line)? == 0 {
            return Err(Error::Closed);
        }
        decode(&line)
    }
}

/// A request as its line: its fields and the command.
pub(crate) fn encode<R: Request>(request: &R) -> String {
    let mut value = serde_json::to_value(request).expect("a request is plain data");
    value
        .as_object_mut()
        .expect("a request is an object")
        .insert("cmd".into(), R::COMMAND.into());
    format!("{value}\n")
}

fn decode<T: serde::de::DeserializeOwned>(line: &str) -> Result<T, Error> {
    let value: Value = serde_json::from_str(line)?;
    if value["ok"] != Value::Bool(true) {
        return Err(Error::Refused(match &value["error"] {
            Value::String(text) => text.clone(),
            other => other.to_string(),
        }));
    }
    Ok(serde_json::from_value(value)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DebugReply, ErrorsRequest};

    #[test]
    fn replies_decode_or_carry_the_refusal() {
        assert_eq!(
            decode::<DebugReply>("{\"ok\":true,\"history\":256}\n").unwrap(),
            DebugReply { history: 256 }
        );
        match decode::<DebugReply>("{\"ok\":false,\"error\":\"no main thread\"}") {
            Err(Error::Refused(text)) => assert_eq!(text, "no main thread"),
            other => panic!("{other:?}"),
        }
        assert!(matches!(
            decode::<DebugReply>("{\"history\":1}"),
            Err(Error::Refused(_))
        ));
        assert!(matches!(decode::<DebugReply>("not json"), Err(Error::Reply(_))));
    }

    #[test]
    fn requests_end_in_a_newline_and_carry_the_command() {
        let line = encode(&ErrorsRequest::default());
        assert!(line.ends_with('\n'));
        let value: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(value["cmd"], "errors");
        assert_eq!(value["limit"], 8);
    }
}
