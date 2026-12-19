//! One versioned, display-only plan summary. A different account or
//! device under the same name must not inherit the previous reader's card.

pub(crate) mod history;

use crate::{app::Ctx, view::Sub, who};
use fastctx_client::background::BriefWatch;
use fastctx_types::{AccountName, Address, HubName, access::HubId, background::brief::Publication};
use jiff::Timestamp;

#[derive(Clone, PartialEq, Eq)]
struct Reader {
    id: HubId,
    hub: HubName,
    account: AccountName,
    opened: Timestamp,
    device: (String, Timestamp),
    source: (String, Timestamp),
}

impl Reader {
    fn here(ctx: &Ctx, address: &Address) -> Option<Self> {
        let (name, account) = who::account_of(ctx, address)?;
        let accounts = &ctx.world.as_ref()?.accounts;
        let network = accounts.hubs.iter().find(|h| h.name == name && h.background_codex)?;
        let opened = network.accounts.iter().find(|a| a.name == account && !a.locked)?.opened;
        let private = |machine: &fastctx_types::MachineName| {
            let member = network.members.iter().find(|m| m.name == *machine || m.was.contains(machine))?;
            if member.home.as_ref() != Some(&account)
                || !member.logins.contains(&account)
                || network.shares.iter().any(|s| s.machine == member.name && s.account != account)
            {
                return None;
            }
            Some((member.key.clone(), member.added))
        };
        let device = private(network.me.as_ref().unwrap_or(&accounts.machine))?;
        let source = private(&address.machine)?;
        Some(Self { id: network.hub.clone(), hub: name, account, opened, device, source })
    }
}

pub(crate) struct Update {
    reader: Reader,
    card: Option<Publication>,
}

impl Update {
    pub(crate) fn visible(&self, ctx: &Ctx, address: &Address) -> Option<&Publication> {
        let card = self.card.as_ref()?;
        (card.owner == *address && Reader::here(ctx, address).as_ref() == Some(&self.reader)).then_some(card)
    }
}

pub(crate) fn subscribe(ctx: &Ctx, address: &Address) -> Option<Sub> {
    let reader = Reader::here(ctx, address)?;
    let name = format!(
        "summary:{}:{}:{}:{}:{}:{}:{}:{}:{}",
        address,
        reader.id,
        reader.hub,
        reader.account,
        reader.opened,
        reader.device.0,
        reader.device.1,
        reader.source.0,
        reader.source.1
    );
    let owner = address.clone();
    Some(Sub::new(name, move |world, tell| async move {
        let send = |card| tell.tell(Update { reader: reader.clone(), card });
        let mut again = fastctx_client::Again::default();
        loop {
            let error = match BriefWatch::open(world.clone(), reader.hub.clone(), reader.account.clone(), owner.clone())
                .await
            {
                Ok(mut watch) => loop {
                    match watch.next().await {
                        Ok(card) => {
                            again.came();
                            if !send(card) {
                                return;
                            }
                        }
                        Err(e) => break e,
                    }
                },
                Err(e) => e,
            };
            if !send(None) || error.is_refused() {
                return;
            }
            again.broke(error.to_string());
            again.pause(&world, None).await;
        }
    }))
}

pub(crate) fn lines(ctx: &Ctx, publication: &Publication, width: usize) -> Vec<ratatui::text::Line<'static>> {
    use crate::{design::Role, text, words::clock};
    use fastctx_types::background::brief::State;
    use ratatui::{
        style::Modifier,
        text::{Line, Span},
    };
    let Some(card) = &publication.brief else { return Vec::new() };
    let ink = |role| ctx.look.text(role);
    let time = clock(publication.at, ctx.now);
    let title = Span::styled(card.title.clone(), ink(Role::Text).add_modifier(Modifier::BOLD));
    let mut lines = text::wrap(
        &[title, Span::styled(format!("   {} · {}", ctx.words.pick("计划", "Plan"), time), ink(Role::Faint))],
        width,
    );
    for step in &card.steps {
        let (mark, role) = match step.state {
            State::Done => ("[x]", Role::Muted),
            State::Focus => ("=>", Role::Alive),
            State::Next => ("[ ]", Role::Text),
            State::Waiting => ("[~]", Role::Muted),
        };
        let label = if step.state == State::Focus { Role::Alive } else { Role::Muted };
        for (index, line) in
            text::wrap_plain(&step.text, ink(role), width.saturating_sub(5).max(1)).into_iter().enumerate()
        {
            let prefix = if index == 0 { format!("{mark:<3}  ") } else { "     ".to_string() };
            let mut spans = vec![Span::styled(prefix, ink(label))];
            spans.extend(line.spans);
            lines.push(Line::from(spans));
        }
    }
    lines
}
