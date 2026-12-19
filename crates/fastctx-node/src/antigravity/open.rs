//! Opening an Antigravity conversation: its record, its process, a new
//! session that reads the World's instructions after Antigravity's own
//! system prompt, then its first words.

use std::sync::Arc;

use fastctx_hosts::acp::antigravity::session_meta;
use fastctx_types::agents::SessionOptions;
use fastctx_types::attachments::Attachment;
use fastctx_types::ipc::Failure;
use fastctx_types::residents::{About, Host, Landed, Origin};
use fastctx_types::{AgentName, MachineName, ResidentId, TownName};
use jiff::Timestamp;

use super::spec::{self, Spec};
use crate::Node;

pub(crate) async fn open_here(
    node: &Arc<Node>,
    typed_on: &MachineName,
    opened: crate::talk::Opened,
    town: Option<TownName>,
    text: String,
    options: SessionOptions,
    attachments: Vec<Attachment>,
) -> Result<(ResidentId, Landed), Failure> {
    let agent = AgentName::try_from(super::HOST).expect("a host name");
    if let Some(town) = &town {
        crate::town::access::ready(node, &opened.acting, town).await?;
    }
    let (id, _opening) = crate::attachments::opening(node, &agent, &opened.acting, town.as_ref(), &attachments).await?;
    {
        let (placing, conversation, typed_on) = (node.clone(), id.clone(), typed_on.clone());
        fastctx_platform::task::blocking(move || {
            crate::placement::location::speaking(&placing, &conversation, &typed_on)
        })
        .await?;
    }
    let origin = Origin::User;
    let _birth =
        crate::here::born(node, &id, opened.acting.clone(), origin.clone(), agent.as_str(), opened.home.as_deref())
            .private_chat(options.private_chat);
    crate::session_options::keep(node, &id, &options).await?;
    crate::focus::open(node, &node.world.conversation(&id), &opened.acting, &opened.focus).await?;
    crate::profile::session::ready(node, &opened.acting).await?;
    let (words, context, heard) = crate::colleagues::instructions_parts(
        node,
        &id,
        town.as_ref(),
        &origin,
        &opened.acting,
        true,
        Default::default(),
    )
    .await?;
    let instructions = Instructions { words, context };
    let cwd = {
        let (node, town) = (node.clone(), town.clone());
        fastctx_platform::task::blocking(move || crate::colleagues::standing(&node, town.as_ref())).await?
    };
    let options_chosen = options.clone();
    // Held until its process is held for it: nothing wakes it meanwhile.
    let starting = node.antigravity.starting(&id);
    let held = starting.lock().await;
    let begun = begin(node, &id, &opened.acting, opened.home.as_deref(), cwd, instructions, &options).await?;
    let model = begun.model.clone();
    let born_at = Timestamp::now();
    let about = About {
        side: false,
        forked_from: None,
        private_chat: options.private_chat,
        mcp_off: options.mcp_off.clone(),
        idle_compaction: Default::default(),
        id: id.clone(),
        host: Host { agent, client: "agy acp".to_string(), version: begun.conversation.version().unwrap_or_default() },
        machine: node.machine(),
        born_at,
        origin,
        session: Some(begun.session.clone()),
        world_started: true,
        native_resumed: false,
        model,
        acting: opened.acting,
        focus: opened.focus,
        home: opened.home,
        login: opened.login,
        born_as: Some(opened.born_as),
        callee: None,
        born_shared: crate::timeline::born_shared::now(node),
    };
    let created = (|| {
        if let Some(town) = &town {
            crate::town::access::check(node, &about.acting, town)?;
        }
        node.residents
            .create(&node.world, about, town, super::idle(born_at))
            .map_err(|error| Failure::new(format!("recording the session: {error}")))
    })();
    if let Err(failure) = created {
        begun.conversation.kill();
        return Err(failure);
    }
    begun.keep(node, &id, &options_chosen)?;
    // Its words may need its process started again, which takes this.
    drop(held);
    crate::context::instructed(node, &id, &heard).await.map_err(|error| Failure::new(error.to_string()))?;
    node.residents.set_instructed(&id, heard);
    let landed =
        crate::talk::talk_here(node, None, typed_on, &id, text, attachments, opened.files_on.as_ref(), None).await?;
    Ok((id, landed))
}

/// A process started and a new session opened in it, not yet held for any
/// conversation: what opening one, or a colleague, begins with.
pub(crate) struct Begun {
    pub conversation: Arc<fastctx_hosts::acp::Conversation>,
    events: tokio::sync::mpsc::UnboundedReceiver<fastctx_hosts::acp::Event>,
    pub session: String,
    pub model: Option<String>,
    mode: Option<String>,
    cwd: std::path::PathBuf,
    words: String,
}

/// What a session is told after Antigravity's own system prompt: who it is
/// and its hands, kept to take the session up again with; then its context as
/// it stands, read anew each time it is taken up (`antigravity::wake`).
pub(crate) struct Instructions {
    pub words: String,
    pub context: String,
}

/// Starts the process of conversation `id`, working for `acting`, in the
/// login `home` and opens a session working in `cwd` that reads
/// `instructions` after Antigravity's own system prompt, on the model and
/// thinking level `options` choose and with the MCP servers they leave on.
pub(crate) async fn begin(
    node: &Arc<Node>,
    id: &ResidentId,
    acting: &fastctx_types::access::Acting,
    home: Option<&std::path::Path>,
    cwd: std::path::PathBuf,
    instructions: Instructions,
    options: &SessionOptions,
) -> Result<Begun, Failure> {
    let (conversation, events) = super::launch::start(node, id, acting, &options.mcp_off, home, &cwd).await?;
    let told = crate::colleagues::joined(&instructions.words, &instructions.context);
    let Some(meta) = session_meta(conversation.greeting(), &told) else {
        conversation.kill();
        return Err(super::untold(&conversation));
    };
    let session = match conversation.new_session(&cwd, Some(meta)).await {
        Ok(session) => session,
        Err(error) => {
            conversation.kill();
            return Err(super::sign_in::or_signed_out(node, &conversation, home, Failure::new(error)));
        }
    };
    let defaults = crate::profile::session::get(node, acting).antigravity;
    let mode = match super::preferences::apply(node, &conversation, options, defaults.as_ref()).await {
        Ok(mode) => mode,
        Err(failure) => {
            conversation.kill();
            return Err(failure);
        }
    };
    if let Some(dir) = home
        .map(std::path::Path::to_path_buf)
        .or_else(|| fastctx_platform::user_home().ok().map(|user| user.join(".gemini")))
    {
        super::models::remember(node, &dir, &conversation.options());
    }
    let model = fastctx_hosts::acp::selected(&conversation.options(), "model")
        .and_then(|model| model.as_str().map(str::to_string));
    Ok(Begun { conversation, events, session, model, mode, cwd, words: instructions.words })
}

impl Begun {
    /// Holds it as conversation `id`'s once its record is written: how its
    /// session is taken up again is kept, and what it tells is applied.
    pub(crate) fn keep(self, node: &Arc<Node>, id: &ResidentId, options: &SessionOptions) -> Result<(), Failure> {
        let (options_told, commands) = (self.conversation.options(), self.conversation.commands());
        let spec = Spec {
            cwd: self.cwd,
            instructions: self.words,
            model: self.model.or_else(|| options.model.clone()),
            effort: super::preferences::current(&options_told, "thought_level")
                .or_else(|| options.reasoning_effort.clone()),
            mode: self.mode,
            options: options_told,
            commands,
            counted: 0,
        };
        if let Err(failure) = spec::write(node, id, &spec) {
            self.conversation.kill();
            return Err(failure);
        }
        super::adopt(node, id, self.conversation, self.events);
        Ok(())
    }
}
