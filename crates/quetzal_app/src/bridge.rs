//! Talking to Selachi and Dronte. Every call blocks: run it off the UI thread.

use std::path::Path;

use eco_link::{
    App, Attachment, LinkClient, LinkError, LinkUri, Opened, Reply, Request, DEFAULT_TIMEOUT,
};

use crate::eco;

/// A longer note goes to the composer as an attached file instead of as typed text.
const INLINE_CHARS: usize = 4_000;

#[derive(Debug, thiserror::Error)]
pub enum BridgeError {
    #[error("La nota está vacía")]
    Empty,
    #[error("{0} no está abierto")]
    NotRunning(&'static str),
    #[error("{0} rechazó la petición: {1}")]
    Refused(&'static str, String),
    #[error("No se pudo hablar con {0}: {1}")]
    Link(&'static str, LinkError),
}

fn title_of(app: App) -> &'static str {
    match app {
        App::Selachi => "Selachi",
        App::Dronte => "Dronte",
        App::Quetzal => "Quetzal",
    }
}

/// What "Enviar a Selachi" sends. Selachi only fills the composer; it never sends the message.
pub fn composer_request(title: &str, body: &str) -> Result<Request, BridgeError> {
    if body.trim().is_empty() {
        return Err(BridgeError::Empty);
    }
    let (text, attachments) = if body.chars().count() <= INLINE_CHARS {
        (body.to_string(), Vec::new())
    } else {
        let file = Attachment {
            name: format!("{}.md", eco::file_stem(title)),
            mime: "text/markdown".into(),
            content: body.as_bytes().to_vec(),
        };
        (format!("Nota adjunta: {title}"), vec![file])
    };
    Ok(Request::SendToComposer { text, attachments })
}

#[derive(Debug, Clone)]
pub struct Bridge {
    selachi: String,
    dronte: String,
    /// A separate data directory: only its own pipes, and nothing is launched.
    isolated: bool,
}

impl Bridge {
    pub fn new(data_dir: Option<&Path>) -> Self {
        Self {
            selachi: eco::pipe_name(App::Selachi, data_dir),
            dronte: eco::pipe_name(App::Dronte, data_dir),
            isolated: data_dir.is_some(),
        }
    }

    fn pipe(&self, app: App) -> &str {
        match app {
            App::Dronte => &self.dronte,
            _ => &self.selachi,
        }
    }

    fn checked(app: App, reply: Reply) -> Result<(), BridgeError> {
        match reply {
            Reply::Ack { ok: false, message } => Err(BridgeError::Refused(title_of(app), message)),
            _ => Ok(()),
        }
    }

    fn failed(app: App, error: LinkError) -> BridgeError {
        match error {
            LinkError::NotRunning => BridgeError::NotRunning(title_of(app)),
            e => BridgeError::Link(title_of(app), e),
        }
    }

    pub fn send_to_composer(&self, title: &str, body: &str) -> Result<(), BridgeError> {
        let request = composer_request(title, body)?;
        let app = App::Selachi;
        let reply = LinkClient::send_to(self.pipe(app), &request, DEFAULT_TIMEOUT)
            .map_err(|e| Self::failed(app, e))?;
        Self::checked(app, reply)
    }

    /// A `StartTask` for Selachi, which only fills the composer.
    pub fn start_task(&self, request: Request) -> Result<(), BridgeError> {
        let app = App::Selachi;
        let reply = LinkClient::send_to(self.pipe(app), &request, DEFAULT_TIMEOUT)
            .map_err(|e| Self::failed(app, e))?;
        Self::checked(app, reply)
    }

    /// Opens a `dronte://` or `selachi://` link in its app, starting it if needed. `true` when
    /// it had to be started.
    pub fn open_uri(&self, uri: &str) -> Result<bool, BridgeError> {
        let parsed: LinkUri = uri
            .parse()
            .map_err(|e: eco_link::UriError| BridgeError::Link("la otra app", e.into()))?;
        let app = parsed.app();
        let opened = if self.isolated {
            let request = Request::Open {
                target: parsed.to_string(),
            };
            LinkClient::send_to(self.pipe(app), &request, DEFAULT_TIMEOUT).map(Opened::Delivered)
        } else {
            LinkClient::open_or_launch(uri)
        };
        match opened.map_err(|e| Self::failed(app, e))? {
            Opened::Delivered(reply) => Self::checked(app, reply).map(|()| false),
            Opened::Launched => Ok(true),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eco_link::{request_channel, LinkServer, ServerConfig};

    #[test]
    fn short_notes_are_text_and_long_ones_an_attachment() {
        assert!(matches!(
            composer_request("t", "  "),
            Err(BridgeError::Empty)
        ));
        assert_eq!(
            composer_request("t", "hola").unwrap(),
            Request::SendToComposer {
                text: "hola".into(),
                attachments: Vec::new()
            }
        );
        let long = "ñ".repeat(INLINE_CHARS + 1);
        let Ok(Request::SendToComposer { text, attachments }) = composer_request("a: b", &long)
        else {
            panic!("expected a composer request");
        };
        assert_eq!(text, "Nota adjunta: a: b");
        assert_eq!(attachments[0].name, "a b.md");
        assert_eq!(attachments[0].content, long.as_bytes());
    }

    #[test]
    fn talks_to_a_running_app_and_reports_a_missing_one() {
        let dir = tempfile::tempdir().unwrap();
        let bridge = Bridge::new(Some(dir.path()));
        assert!(matches!(
            bridge.send_to_composer("t", "x"),
            Err(BridgeError::NotRunning("Selachi"))
        ));
        assert!(matches!(
            bridge.open_uri("dronte://query/1"),
            Err(BridgeError::NotRunning("Dronte"))
        ));
        assert!(bridge.open_uri("dronte://nada").is_err());

        let (handler, requests) = request_channel(DEFAULT_TIMEOUT);
        let mut config = ServerConfig::new(App::Selachi);
        config.pipe_name = bridge.selachi.clone();
        let _server = LinkServer::spawn_with(config, handler).unwrap();
        let app = std::thread::spawn(move || {
            let first = requests.recv_blocking().unwrap();
            first.responder.reply(Reply::ok("ok"));
            let second = requests.recv_blocking().unwrap();
            second.responder.reply(Reply::error("no"));
            (first.request, second.request)
        });
        bridge.send_to_composer("t", "hola").unwrap();
        assert!(matches!(
            bridge.open_uri("selachi://chat/3"),
            Err(BridgeError::Refused("Selachi", _))
        ));
        let (sent, opened) = app.join().unwrap();
        assert_eq!(sent, composer_request("t", "hola").unwrap());
        assert_eq!(
            opened,
            Request::Open {
                target: "selachi://chat/3".into()
            }
        );
    }
}
