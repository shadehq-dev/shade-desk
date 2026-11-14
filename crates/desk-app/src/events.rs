//! News for the window, each an object with a `type`: lib.rs attaches the sender that makes it the Tauri event `desk`;
//! while the app is worked on, the development bridge's listeners get it too. (No Tauri types here, so the tests run
//! without a window.)

use serde_json::Value;
use std::sync::Mutex;
use std::sync::mpsc::{Receiver, Sender, channel};

type Sink = Box<dyn Fn(&Value) + Send + Sync>;

#[derive(Default)]
pub struct Events {
    window: Mutex<Option<Sink>>,
    listeners: Mutex<Vec<Sender<String>>>,
}

impl Events {
    /// How news reaches the window.
    pub fn attach(&self, window: Sink) {
        *self.window.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(window);
    }

    pub fn send(&self, news: &Value) {
        if let Some(window) = self
            .window
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .as_ref()
        {
            window(news);
        }
        let text = news.to_string();
        self.listeners
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .retain(|listener| listener.send(text.clone()).is_ok());
    }

    /// A listener for the development bridge: every message, as JSON text.
    pub fn listen(&self) -> Receiver<String> {
        let (sender, receiver) = channel();
        self.listeners
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push(sender);
        receiver
    }
}
