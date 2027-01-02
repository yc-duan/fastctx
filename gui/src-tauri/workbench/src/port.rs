//! Types injected by the editor command adapter. Page-provided JSON cannot
//! specify an executable, a shell state, or the result of a native dialog.

use crate::{
    pipe::Output,
    window::{Dialogs, Page},
};
pub(crate) use fastctx_gui_command::editor_command as command;
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Map, Value};
use std::{future::Future, path::PathBuf, pin::Pin, sync::Arc};
pub(crate) use tokio::task as async_runtime;

pub type Task = Pin<Box<dyn Future<Output = Result<(), String>> + Send>>;
pub type Handler = fn(Invocation) -> Task;

pub struct State<'a, T>(&'a T);
impl<T> std::ops::Deref for State<'_, T> {
    type Target = T;
    fn deref(&self) -> &T {
        self.0
    }
}

pub trait Provided {
    fn of(page: &Page) -> &Self;
}

macro_rules! provide {
    ($ty:ty, $field:ident) => {
        impl Provided for $ty {
            fn of(page: &Page) -> &Self {
                &page.$field
            }
        }
    };
}
provide!(crate::Shell, shell);
provide!(crate::page_upload::Uploads, uploads);
provide!(crate::legacy_jobs::Listing, listing);
provide!(crate::remote_world::Sessions, sessions);
provide!(crate::export_text::Exports, exports);

#[derive(Clone)]
pub struct Webview {
    pub epoch: u64,
    pub out: Output,
    pub dialogs: Arc<Dialogs>,
    pub cache: Arc<PathBuf>,
}
pub type WebviewWindow = Webview;
pub type AppHandle = Webview;

pub(crate) fn cache(app: &AppHandle) -> Result<PathBuf, String> {
    Ok((*app.cache).clone())
}

pub struct Invocation {
    pub id: u64,
    pub parameters: Map<String, Value>,
    pub page: Arc<Page>,
}

impl Invocation {
    pub fn state<T: Provided>(&self) -> State<'_, T> {
        State(T::of(&self.page))
    }

    pub fn handle(&self) -> Webview {
        self.page.handle.clone()
    }

    pub fn channel<T>(&self, id: ipc::JavaScriptChannelId) -> ipc::Channel<T> {
        id.channel_on(self.handle())
    }

    pub fn arguments(&mut self) -> Arguments {
        Arguments(std::mem::take(&mut self.parameters))
    }

    pub fn send(&self, kind: &str, value: impl Serialize) -> Result<(), String> {
        let view = &self.page.handle;
        view.out.post(view.epoch, self.id, kind, value)
    }

    pub async fn binary(&self, response: ipc::Response) -> Result<(), String> {
        let view = &self.page.handle;
        view.out.binary(view.epoch, self.id, response.0).await
    }
}

pub struct Arguments(Map<String, Value>);
impl Arguments {
    pub fn take<T: DeserializeOwned>(&mut self, key: &'static str) -> Result<T, String> {
        serde_json::from_value(self.0.remove(key).unwrap_or(Value::Null))
            .map_err(|_| format!("Invalid editor argument: {key}."))
    }

    pub fn finish(self) -> Result<(), String> {
        if self.0.is_empty() { Ok(()) } else { Err("Unexpected editor argument.".into()) }
    }
}

pub mod ipc {
    use super::Webview;
    use serde::{Deserialize, Serialize};
    use std::{marker::PhantomData, num::NonZeroU32, sync::Arc};

    pub struct Response(pub(super) Vec<u8>);
    impl Response {
        pub fn new(body: Vec<u8>) -> Self {
            Self(body)
        }
    }

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    pub struct JavaScriptChannelId {
        channel: NonZeroU32,
    }

    impl JavaScriptChannelId {
        pub fn channel_on<T>(self, view: Webview) -> Channel<T> {
            Channel(Arc::new(Binding { id: self.channel.get().into(), view }), PhantomData)
        }
    }

    struct Binding {
        id: u64,
        view: Webview,
    }
    impl Drop for Binding {
        fn drop(&mut self) {
            let _ = self.view.out.post(self.view.epoch, self.id, "end", ());
        }
    }

    pub struct Channel<T>(Arc<Binding>, PhantomData<fn(T)>);
    impl<T> Clone for Channel<T> {
        fn clone(&self) -> Self {
            Self(self.0.clone(), PhantomData)
        }
    }
    impl<T: Serialize> Channel<T> {
        pub fn send(&self, message: T) -> Result<(), String> {
            let view = &self.0.view;
            view.out.post(view.epoch, self.0.id, "push", message).map_err(|_| view.out.disconnect())
        }
    }
}
