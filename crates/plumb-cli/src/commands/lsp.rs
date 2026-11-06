//! `plumb lsp`: the language server for mod sources on stdio, which editors start. It pipes the
//! stream to the daemon's `/lsp`, starting the daemon if none is running, and exits when either
//! side closes; an editor's language client then starts it again.

use anyhow::Result;
use futures_util::{SinkExt as _, StreamExt as _};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest as _;

use crate::context::Context;

pub fn run(cx: &Context) -> Result<()> {
    let daemon = plumb_server::DaemonFile::find_or_start(&cx.daemon_file()?, &|| super::daemon::start_daemon(cx))?;
    tokio::runtime::Runtime::new()?.block_on(pipe(daemon))
}

async fn pipe(daemon: plumb_server::DaemonFile) -> Result<()> {
    let mut request = format!("ws://127.0.0.1:{}/lsp", daemon.port).into_client_request()?;
    request
        .headers_mut()
        .insert("Authorization", format!("Bearer {}", daemon.token).parse()?);
    let (socket, _) = tokio_tungstenite::connect_async(request).await?;
    let (mut sink, mut stream) = socket.split();
    let up = async {
        let mut stdin = tokio::io::stdin();
        let mut buf = vec![0; 1 << 16];
        loop {
            let n = stdin.read(&mut buf).await?;
            if n == 0 {
                break;
            }
            sink.send(Message::Binary(buf[..n].to_vec().into())).await?;
        }
        sink.close().await?;
        anyhow::Ok(())
    };
    let down = async {
        let mut stdout = tokio::io::stdout();
        while let Some(m) = stream.next().await {
            match m? {
                Message::Binary(b) => {
                    stdout.write_all(&b).await?;
                    stdout.flush().await?;
                }
                Message::Close(_) => break,
                _ => {}
            }
        }
        anyhow::Ok(())
    };
    tokio::select! {
        r = up => r,
        r = down => r,
    }
}
