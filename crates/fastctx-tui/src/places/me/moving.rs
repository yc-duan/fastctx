//! Moving a network's hub to another of its administrator's machines: the
//! machines that could take it, then the move step by step as the hub
//! tells it, with what waits for someone at the new place, who has not
//! followed yet, and what is left of the old place: calling the move off,
//! trying a step again, stopping the old place forwarding, deleting its
//! data.

use std::net::{IpAddr, SocketAddr};
use std::time::Duration;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use fastctx_types::hub_move::{HubMove, HubMoveReply, HubMoveRequest, MoveStage, MoveTarget, OldPlace, Waiting};
use fastctx_types::{AccountName, HubName, MachineName};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use crate::app::{Act, Ctx};
use crate::design::Role;
use crate::kit::fields::{Field, Form, Formed};
use crate::kit::panel::{Answer, Confirm};
use crate::pages::{List, Sheet, quiet, wrong};
use crate::paint::{self, Row};
use crate::text;
use crate::view::{Ask, Got, Sub, View};

/// How often the move is read again while it is on the screen.
const AGAIN: Duration = Duration::from_secs(2);
/// The port a hub listens on where none is known.
const PORT: u16 = 7443;
/// The steps drawn, in order.
const STAGES: [MoveStage; 6] = [
    MoveStage::Preparing,
    MoveStage::Service,
    MoveStage::Reaching,
    MoveStage::Copying,
    MoveStage::Switching,
    MoveStage::Following,
];

/// The machines that could take the hub, and the port it listens on now.
type Targets = (Vec<MoveTarget>, Option<u16>);

enum Came {
    Targets(Result<Targets, String>),
    Moves(Result<Vec<HubMove>, String>),
    Done(Result<(), String>),
}

#[derive(Clone, PartialEq)]
enum Spot {
    Target(MachineName),
    CallOff,
    Retry,
    Stop(String),
    Delete(String),
}

enum Over {
    Start(MachineName, Form),
    Sure(HubMoveRequest, Confirm),
}

pub(super) struct MovingPage {
    hub: HubName,
    admin: AccountName,
    targets: Option<Result<Targets, String>>,
    moves: Option<Result<Vec<HubMove>, String>>,
    list: List,
    over: Option<Over>,
    said: Option<(String, bool)>,
}

impl MovingPage {
    pub(super) fn new(hub: HubName, admin: AccountName) -> Self {
        Self { hub, admin, targets: None, moves: None, list: List::default(), over: None, said: None }
    }

    fn ask(&self, request: HubMoveRequest) -> Ask {
        let (hub, admin) = (self.hub.clone(), self.admin.clone());
        Ask::new(move |world| async move {
            let reading = matches!(request, HubMoveRequest::Targets | HubMoveRequest::Status);
            let reply = world.hub_move(Some(hub), admin, request).await.map_err(|error| error.to_string());
            match reply {
                Ok(HubMoveReply::Targets { machines, port }) => Came::Targets(Ok((machines, port))),
                Ok(HubMoveReply::Moves { moves }) if reading => Came::Moves(Ok(moves)),
                Ok(HubMoveReply::Moves { .. }) => Came::Done(Ok(())),
                Err(why) if reading => Came::Moves(Err(why)),
                Err(why) => Came::Done(Err(why)),
            }
        })
    }

    /// The move to show: one under way, else the newest.
    fn current(&self) -> Option<&HubMove> {
        let Some(Ok(moves)) = &self.moves else { return None };
        moves
            .iter()
            .find(|one| !matches!(one.stage, MoveStage::Done | MoveStage::Cancelled))
            .or_else(|| moves.iter().find(|one| one.stage == MoveStage::Done && one.following.is_some()))
    }

    fn spots(&self) -> Vec<Spot> {
        if let Some(current) = self.current() {
            let mut spots = Vec::new();
            if current.stage < MoveStage::Switching {
                spots.push(Spot::CallOff);
            }
            if current.error.is_some() {
                spots.push(Spot::Retry);
            }
            match current.following.as_ref().map(|following| &following.old) {
                Some(OldPlace::Forwarding) => spots.push(Spot::Stop(current.id.clone())),
                Some(OldPlace::Stopped { .. }) => spots.push(Spot::Delete(current.id.clone())),
                _ => {}
            }
            return spots;
        }
        match &self.targets {
            Some(Ok((targets, _))) => targets.iter().map(|target| Spot::Target(target.name.clone())).collect(),
            _ => Vec::new(),
        }
    }

    /// The form that starts the move to `target`.
    fn start_form(&self, ctx: &Ctx, target: &MoveTarget, port: Option<u16>) -> Form {
        let words = &ctx.words;
        let mut options: Vec<(String, String, bool)> = Vec::new();
        if let Some(seen) = target.seen {
            options.push((format!("{seen}"), seen.to_string(), true));
        }
        for interface in &target.interfaces {
            let address = interface.address.to_string();
            if options.iter().all(|(_, value, _)| *value != address) {
                options.push((format!("{address} · {}", interface.interface), address, target.seen.is_none()));
            }
        }
        let mut fields = vec![
            Field::ticks("at", words.move_addresses(), options),
            Field::text("port", words.move_port(), &port.unwrap_or(PORT).to_string()).needed(),
        ];
        if target.sleeps {
            fields.push(Field::said("sleeps", "", words.move_sleeps()));
        }
        fields.push(Field::said("what", "", words.move_what()));
        fields.push(Field::text("name", words.move_type_name(self.hub.as_str()), "").needed());
        Form::new(words.move_title(target.name.as_str()), words.move_go(), fields)
    }

    fn rows(&self, ctx: &Ctx, width: usize) -> Vec<Row> {
        let look = &ctx.look;
        let words = &ctx.words;
        let mut rows = Vec::new();
        let mut item = 0;
        if let Some(current) = self.current() {
            let head = if current.stage >= MoveStage::Following {
                words.move_moved(current.to.as_str())
            } else {
                words.move_to(current.to.as_str())
            };
            paint::open_section(&mut rows, paint::section(words.admin_move(), look));
            rows.push(Row::new(Line::from(Span::styled(head, look.text(Role::Text)))));
            rows.push(Row::blank());
            for stage in STAGES {
                let (mark, role) = if current.stage == MoveStage::Cancelled {
                    ("◦", Role::Faint)
                } else if stage < current.stage || current.stage == MoveStage::Done {
                    (crate::transcript::DOT, Role::Alive)
                } else if stage == current.stage {
                    (crate::transcript::DOT, if current.error.is_some() { Role::Wrong } else { Role::Accent })
                } else {
                    ("◦", Role::Faint)
                };
                rows.push(Row::new(Line::from(vec![
                    Span::styled(mark, look.text(role)),
                    Span::raw(" "),
                    Span::styled(
                        words.move_stage(stage),
                        look.text(if role == Role::Faint { Role::Faint } else { Role::Text }),
                    ),
                ])));
            }
            if current.stage == MoveStage::Cancelled {
                rows.push(Row::new(quiet(ctx, words.move_stage(MoveStage::Cancelled))));
            }
            if let Some(error) = &current.error {
                rows.push(Row::blank());
                rows.extend(text::wrap_plain(error, look.text(Role::Wrong), width).into_iter().map(Row::new));
            }
            if let Some(Waiting::Service { os, .. }) = &current.waiting {
                rows.push(Row::blank());
                let said = words.move_install_there(current.to.as_str(), os == "windows");
                rows.extend(text::wrap_plain(&said, look.text(Role::Caution), width).into_iter().map(Row::new));
            }
            if let Some(following) = &current.following {
                rows.push(Row::blank());
                let said = words.move_following(following.machines.len(), following.devices.len());
                rows.push(Row::new(Line::from(Span::styled(said, look.text(Role::Muted)))));
                let names: Vec<String> =
                    following.machines.iter().chain(&following.devices).map(ToString::to_string).collect();
                if !names.is_empty() {
                    rows.extend(
                        text::wrap_plain(&names.join(words.listed()), look.text(Role::Faint), width)
                            .into_iter()
                            .map(Row::new),
                    );
                }
                rows.push(Row::new(Line::from(Span::styled(words.move_old(&following.old), look.text(Role::Muted)))));
            }
            rows.push(Row::blank());
            for spot in self.spots() {
                let (said, role) = match spot {
                    Spot::CallOff => (words.move_call_off(), Role::Wrong),
                    Spot::Retry => (words.move_retry(), Role::Accent),
                    Spot::Stop(_) => (words.move_stop(), Role::Wrong),
                    Spot::Delete(_) => (words.move_delete(), Role::Wrong),
                    Spot::Target(_) => continue,
                };
                rows.push(Row::new(Line::from(Span::styled(said, look.text(role)))).item(item));
                item += 1;
            }
            return rows;
        }
        paint::open_section(&mut rows, paint::section(words.move_choose(), look));
        match &self.targets {
            None => rows.push(Row::new(quiet(ctx, words.machines_reading()))),
            Some(Err(why)) => rows.push(Row::new(wrong(ctx, text::first_line(why)))),
            Some(Ok((targets, _))) => {
                for target in targets {
                    let usable = target.unavailable.is_none() && !target.hosts_hub;
                    let mut spans = vec![Span::styled(
                        target.name.to_string(),
                        look.text(if usable { Role::Text } else { Role::Faint }),
                    )];
                    if let Some(os) = &target.os {
                        spans.push(Span::styled(format!("  {os}"), look.text(Role::Faint)));
                    }
                    let why = if target.hosts_hub {
                        words.move_why_not("hosts_hub").to_string()
                    } else {
                        target.unavailable.as_deref().map(|why| words.move_why_not(why).to_string()).unwrap_or_default()
                    };
                    rows.push(
                        Row::new(Line::from(spans))
                            .right(Line::from(Span::styled(why, look.text(Role::Faint))))
                            .item(item),
                    );
                    item += 1;
                }
            }
        }
        rows
    }
}

impl View for MovingPage {
    fn start(&mut self, _ctx: &Ctx) -> Vec<Ask> {
        vec![self.ask(HubMoveRequest::Status), self.ask(HubMoveRequest::Targets)]
    }

    fn subs(&self, _ctx: &Ctx, top: bool) -> Vec<Sub> {
        if !top || self.current().is_none() {
            return Vec::new();
        }
        let (hub, admin) = (self.hub.clone(), self.admin.clone());
        vec![Sub::new(format!("hub-move:{hub}"), move |world, tell| async move {
            loop {
                tokio::time::sleep(AGAIN).await;
                let came = match world.hub_move(Some(hub.clone()), admin.clone(), HubMoveRequest::Status).await {
                    Ok(HubMoveReply::Moves { moves }) => Came::Moves(Ok(moves)),
                    Ok(_) => continue,
                    Err(error) => Came::Moves(Err(error.to_string())),
                };
                if !tell.tell(came) {
                    return;
                }
            }
        })]
    }

    fn typing(&self) -> bool {
        self.over.is_some()
    }

    fn paste(&mut self, _ctx: &Ctx, pasted: String) -> Act {
        match &mut self.over {
            Some(Over::Start(_, form)) => form.paste(&pasted),
            Some(Over::Sure(_, confirm)) => confirm.paste(&pasted),
            None => {}
        }
        Act::Stay
    }

    fn got(&mut self, ctx: &Ctx, got: Got) -> Act {
        let Ok(came) = got.downcast::<Came>() else { return Act::Stay };
        match *came {
            Came::Targets(targets) => self.targets = Some(targets),
            Came::Moves(moves) => {
                if moves.is_ok() || self.moves.is_none() {
                    self.moves = Some(moves);
                }
            }
            Came::Done(Ok(())) => {
                self.over = None;
                return Act::Ask(self.ask(HubMoveRequest::Status));
            }
            Came::Done(Err(why)) => {
                let why = crate::problem::said(&ctx.words, &why);
                match &mut self.over {
                    Some(Over::Start(_, form)) => form.failed(why),
                    Some(Over::Sure(_, confirm)) => confirm.failed(why),
                    None => self.said = Some((why, true)),
                }
            }
        }
        Act::Stay
    }

    fn key(&mut self, ctx: &Ctx, key: KeyEvent) -> Act {
        let words = &ctx.words;
        match &mut self.over {
            Some(Over::Start(to, form)) => {
                return match form.key(ctx, &key) {
                    Formed::Nothing => Act::Stay,
                    Formed::Left => {
                        self.over = None;
                        Act::Stay
                    }
                    Formed::Send => {
                        if form.text("name") != self.hub.as_str() {
                            form.wrong("name", words.move_type_name(self.hub.as_str()));
                            return Act::Stay;
                        }
                        let port = match form.text("port").parse::<u16>() {
                            Ok(port) if port > 0 => port,
                            _ => {
                                form.wrong("port", words.move_port_wrong());
                                return Act::Stay;
                            }
                        };
                        let addresses: Vec<SocketAddr> = form
                            .ticked("at")
                            .iter()
                            .filter_map(|ip| ip.parse::<IpAddr>().ok())
                            .map(|ip| SocketAddr::new(ip, port))
                            .collect();
                        if addresses.is_empty() {
                            form.wrong("at", words.move_pick_one());
                            return Act::Stay;
                        }
                        form.working(ctx);
                        let to = to.clone();
                        Act::Ask(self.ask(HubMoveRequest::Start { to, addresses }))
                    }
                };
            }
            Some(Over::Sure(request, confirm)) => {
                return match confirm.key(&key) {
                    Answer::Nothing => Act::Stay,
                    Answer::Left => {
                        self.over = None;
                        Act::Stay
                    }
                    Answer::Go => {
                        confirm.working();
                        let request = request.clone();
                        Act::Ask(self.ask(request))
                    }
                };
            }
            None => {}
        }
        let spots = self.spots();
        if self.list.key(&key, spots.len()) {
            return Act::Stay;
        }
        if key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) {
            return Act::Stay;
        }
        self.said = None;
        match key.code {
            KeyCode::Esc | KeyCode::Backspace => Act::Back,
            KeyCode::Enter => match spots.get(self.list.selected).cloned() {
                Some(Spot::Target(name)) => {
                    let Some(Ok((targets, port))) = &self.targets else { return Act::Stay };
                    let Some(target) = targets.iter().find(|target| target.name == name) else { return Act::Stay };
                    if target.unavailable.is_some() || target.hosts_hub {
                        return Act::Stay;
                    }
                    let form = self.start_form(ctx, target, *port);
                    self.over = Some(Over::Start(name, form));
                    Act::Stay
                }
                Some(Spot::CallOff) => {
                    let confirm = Confirm::new(words.move_call_off(), String::new(), words.move_call_off()).grave();
                    self.over = Some(Over::Sure(HubMoveRequest::Cancel, confirm));
                    Act::Stay
                }
                Some(Spot::Retry) => Act::Ask(self.ask(HubMoveRequest::Retry)),
                Some(Spot::Stop(id)) => {
                    let names: Vec<String> = self
                        .current()
                        .and_then(|current| current.following.as_ref())
                        .map(|following| {
                            following.machines.iter().chain(&following.devices).map(ToString::to_string).collect()
                        })
                        .unwrap_or_default();
                    let confirm =
                        Confirm::new(words.move_stop_title(), words.move_stop_what(&names), words.move_stop()).grave();
                    self.over = Some(Over::Sure(HubMoveRequest::StopForwarding { id }, confirm));
                    Act::Stay
                }
                Some(Spot::Delete(id)) => {
                    let confirm =
                        Confirm::new(words.move_delete_title(), words.move_delete_what(), words.move_delete()).grave();
                    self.over = Some(Over::Sure(HubMoveRequest::DeleteOld { id }, confirm));
                    Act::Stay
                }
                None => Act::Stay,
            },
            _ => Act::Stay,
        }
    }

    fn draw(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect) {
        let look = &ctx.look;
        let words = &ctx.words;
        let width = paint::frame(area).body.width.min(76) as usize;
        let rows = self.rows(ctx, width);
        self.list.clamp(self.spots().len());
        let keys: Vec<(&str, &str)> = vec![("Enter", words.me_key_change()), ("Esc", words.kit_back())];
        let note = self
            .said
            .as_ref()
            .map(|(said, bad)| if *bad { wrong(ctx, said.clone()) } else { quiet(ctx, said.clone()) });
        let right = Line::from(Span::styled(format!("{} · {}", self.hub, self.admin), look.text(Role::Faint)));
        let crumbs = vec![words.me().to_string(), words.me_admin().to_string(), words.admin_move().to_string()];
        let page = Sheet { place: None, crumbs, right, rows, keys, note };
        crate::pages::sheet(ctx, frame, area, &page, &mut self.list);
        match &mut self.over {
            Some(Over::Start(_, form)) => form.draw_panel(ctx, frame, area, None),
            Some(Over::Sure(_, confirm)) => confirm.draw(ctx, frame, area),
            None => {}
        }
    }
}
