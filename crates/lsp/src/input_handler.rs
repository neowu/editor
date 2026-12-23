use std::str;
use std::sync::Arc;

use exception::Exception;
use exception::exception;
use futures::AsyncBufReadExt as _;
use futures::AsyncRead;
use futures::AsyncReadExt as _;
use futures::SinkExt as _;
use futures::channel::mpsc::Receiver;
use futures::channel::mpsc::Sender;
use futures::channel::mpsc::channel;
use futures::io::BufReader;
use gpui::BackgroundExecutor;
use gpui::Task;
use log::warn;
use parking_lot::Mutex;
use rustc_hash::FxHashMap;

use crate::message::AnyResponse;
use crate::message::CONTENT_LEN_HEADER;
use crate::message::NotificationOrRequest;
use crate::message::RequestId;
use crate::message::ResponseError;

const HEADER_DELIMITER: &[u8; 4] = b"\r\n\r\n";

/// When full, the reader stops reading stdout so the OS pipe backpressures the server instead of
/// buffering without limit while the foreground is unresponsive.
const INCOMING_MESSAGE_QUEUE_CAPACITY: usize = 128;

/// Dropped on arrival: some servers (yaml-language-server) send it with no way to turn it off.
const TELEMETRY_METHOD: &str = "telemetry/event";

/// Handler for stdout of language server.
pub(crate) struct LspStdoutHandler {
    pub(super) loop_handle: Task<Result<(), Exception>>,
    pub(super) incoming_messages: Receiver<NotificationOrRequest>,
}

async fn read_headers<Stdout>(reader: &mut BufReader<Stdout>, buffer: &mut Vec<u8>) -> Result<(), Exception>
where
    Stdout: AsyncRead + Unpin + Send + 'static,
{
    loop {
        if buffer.len() >= HEADER_DELIMITER.len()
            && buffer[(buffer.len() - HEADER_DELIMITER.len())..] == HEADER_DELIMITER[..]
        {
            return Ok(());
        }

        if reader.read_until(b'\n', buffer).await? == 0 {
            return Err(exception!("cannot read LSP message headers"));
        }
    }
}

impl LspStdoutHandler {
    pub(crate) fn new<Input>(
        stdout: Input,
        response_handlers: Arc<Mutex<Option<FxHashMap<RequestId, ResponseHandler>>>>,
        io_handlers: Arc<Mutex<FxHashMap<i32, IoHandler>>>,
        cx: &BackgroundExecutor,
    ) -> Self
    where
        Input: AsyncRead + Unpin + Send + 'static,
    {
        let (tx, notifications_channel) = channel(INCOMING_MESSAGE_QUEUE_CAPACITY);
        let loop_handle = cx.spawn(Self::handler(stdout, tx, response_handlers, io_handlers));
        Self { loop_handle, incoming_messages: notifications_channel }
    }

    async fn handler<Input>(
        stdout: Input,
        mut notifications_sender: Sender<NotificationOrRequest>,
        response_handlers: Arc<Mutex<Option<FxHashMap<RequestId, ResponseHandler>>>>,
        io_handlers: Arc<Mutex<FxHashMap<i32, IoHandler>>>,
    ) -> Result<(), Exception>
    where
        Input: AsyncRead + Unpin + Send + 'static,
    {
        let mut stdout = BufReader::new(stdout);

        let mut buffer = Vec::new();

        loop {
            buffer.clear();

            read_headers(&mut stdout, &mut buffer).await?;

            let headers = str::from_utf8(&buffer)?;

            let message_len = headers
                .split('\n')
                .find(|line| line.starts_with(CONTENT_LEN_HEADER))
                .and_then(|line| line.strip_prefix(CONTENT_LEN_HEADER))
                .ok_or_else(|| exception!("invalid LSP message header {headers:?}"))?
                .trim_end()
                .parse()?;

            buffer.resize(message_len, 0);
            stdout.read_exact(&mut buffer).await?;

            if let Ok(message) = str::from_utf8(&buffer) {
                log::trace!("incoming message: {message}");
                for handler in io_handlers.lock().values_mut() {
                    handler(IoKind::StdOut, message);
                }
            }

            if let Ok(msg) = serde_json::from_slice::<NotificationOrRequest>(&buffer) {
                if msg.method != TELEMETRY_METHOD {
                    notifications_sender.send(msg).await?;
                }
            } else if let Ok(AnyResponse { id, error, result, .. }) = serde_json::from_slice(&buffer) {
                let handler = { response_handlers.lock().as_mut().and_then(|handlers| handlers.remove(&id)) };
                if let Some(handler) = handler {
                    if let Some(error) = error {
                        handler(Err(error)).await;
                    } else if let Some(result) = result {
                        handler(Ok(result.get().into())).await;
                    } else {
                        handler(Ok("null".into())).await;
                    }
                }
            } else {
                warn!("failed to deserialize LSP message:\n{}", str::from_utf8(&buffer)?);
            }
        }
    }
}

pub(crate) type ResponseHandler = Box<dyn Send + FnOnce(Result<String, ResponseError>) -> Task<()>>;

pub(crate) type IoHandler = Box<dyn Send + FnMut(IoKind, &str)>;

/// Kind of language server stdio given to an IO handler.
#[derive(Debug, Clone, Copy)]
pub enum IoKind {
    StdOut,
    StdIn,
    StdErr,
}

#[cfg(test)]
mod tests {
    use futures::StreamExt as _;
    use futures::executor::block_on;
    use futures::io::Cursor;

    use super::*;

    #[test]
    fn handler_drops_telemetry_and_forwards_other_notifications() {
        let stdout = [
            r#"{"jsonrpc":"2.0","method":"telemetry/event","params":{"name":"yaml.schema.configured"}}"#,
            r#"{"jsonrpc":"2.0","method":"window/logMessage","params":{"type":3,"message":"hi"}}"#,
        ]
        .map(|message| format!("{CONTENT_LEN_HEADER}{}\r\n\r\n{message}", message.len()))
        .concat();
        let (tx, rx) = channel(INCOMING_MESSAGE_QUEUE_CAPACITY);

        let result =
            block_on(LspStdoutHandler::handler(Cursor::new(stdout.into_bytes()), tx, Arc::default(), Arc::default()));

        result.expect_err("the handler ends when stdout closes");
        let methods: Vec<String> = block_on(rx.map(|message| message.method).collect());
        assert_eq!(methods, ["window/logMessage"]);
    }
}
