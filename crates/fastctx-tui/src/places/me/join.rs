//! Joining a network from the terminal: with a hub's address, an account and
//! its password, or opening a new account where the hub lets anyone; with a
//! code another device made, told first what it lets this computer into;
//! or making a network on this computer, which hands the terminal to
//! `fastctx hub init` and then logs in to it. Once in, start at boot is set
//! up as it is from the graphical interface.

use crossterm::event::{KeyCode, KeyEvent};
use fastctx_types::accounts::TokenPeek;
use fastctx_types::calls::HostCommand;
use fastctx_types::{AccountName, MachineName};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use crate::app::{Act, Ctx};
use crate::design::Role;
use crate::kit::fields::{Field, Form, Formed};
use crate::pages::{List, Sheet};
use crate::paint::Row;
use crate::view::{Ask, Got, Returned, View};

/// The port a hub listens on where none is given.
const PORT: u16 = 7443;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Joining {
    Password,
    Token,
    Found,
}

enum Came {
    /// Logged in: the network, this computer's name there, the account, and
    /// whether start at boot was set up.
    Joined(Result<(String, String, String, Result<fastctx_install::service::Kept, String>), String>),
    /// What a code lets this computer into.
    Peeked(Result<Option<TokenPeek>, String>),
}

pub(super) struct JoinPage {
    joining: Joining,
    form: Form,
    /// The code read before it is used, and what its hub told of it.
    peeked: Option<(String, Option<TokenPeek>)>,
    /// What came of it, a line each.
    result: Option<Vec<Line<'static>>>,
    /// The hub made here, to log in to once `fastctx hub init` is done.
    founded: Option<(String, AccountName, bool)>,
    list: List,
}

/// This computer's name: the one every network knows it by, fixed once it
/// is on any.
fn name_here(ctx: &Ctx) -> (String, bool) {
    match &ctx.world {
        Some(world) => (world.accounts.machine.to_string(), !world.accounts.hubs.is_empty()),
        None => (String::new(), false),
    }
}

impl JoinPage {
    pub(super) fn new(ctx: &Ctx, joining: Joining) -> Self {
        let form = Self::form(ctx, joining, None);
        Self { joining, form, peeked: None, result: None, founded: None, list: List::default() }
    }

    fn form(ctx: &Ctx, joining: Joining, prefill: Option<(String, AccountName)>) -> Form {
        let words = &ctx.words;
        let (name, fixed) = name_here(ctx);
        let name_field = if fixed {
            Field::said("name", words.join_name(), name.clone())
        } else {
            Field::text("name", words.join_name(), &name).hint(words.join_name_hint())
        };
        match joining {
            Joining::Password => {
                let (address, account) =
                    prefill.map_or((String::new(), String::new()), |(address, account)| (address, account.to_string()));
                let ways = vec![
                    (words.join_existing().to_string(), "login".to_string()),
                    (words.join_register().to_string(), "open".to_string()),
                ];
                let fields = vec![
                    Field::text("hub", words.join_address(), &address).hint(words.join_address_hint()).needed(),
                    Field::text("account", words.join_account(), &account).hint(words.join_account_hint()).needed(),
                    Field::secret("password", words.join_password()).needed(),
                    Field::choice("way", words.join_way(), ways, "login"),
                    Field::secret("again", words.join_again()).hint(words.join_again_hint()),
                    name_field,
                ];
                Form::new(words.me_join(), words.join_go(), fields)
            }
            Joining::Token => {
                let fields = vec![
                    Field::text("token", words.join_token(), "").hint(words.join_token_hint()).needed(),
                    name_field,
                ];
                Form::new(words.me_join_token(), words.join_peek(), fields)
            }
            Joining::Found => {
                let fields = vec![
                    Field::text("network", words.join_network(), "").hint(words.join_network_hint()).needed(),
                    Field::text("admin", words.join_admin(), "").hint(words.join_account_hint()).needed(),
                    Field::text("public", words.join_public(), &format!(":{PORT}"))
                        .hint(words.join_public_hint())
                        .needed(),
                    Field::toggle("service", words.join_service(), true),
                    Field::said("what", "", words.join_found_what()),
                ];
                Form::new(words.me_found(), words.join_found_go(), fields)
            }
        }
    }

    /// The account and password typed, checked before they go to the hub.
    fn credentials(&mut self, ctx: &Ctx, opening: bool) -> Option<(AccountName, String)> {
        let words = &ctx.words;
        let account = match AccountName::try_from(self.form.text("account")) {
            Ok(account) => account,
            Err(_) => {
                self.form.wrong("account", words.join_account_hint());
                return None;
            }
        };
        let password = self.form.raw("password");
        if opening {
            if password != self.form.raw("again") {
                self.form.wrong("again", words.me_passwords_differ());
                return None;
            }
            if let Some(problem) = fastctx_types::password::problem(account.as_str(), &password) {
                self.form.wrong("password", words.me_password_problem(&problem));
                return None;
            }
        }
        Some((account, password))
    }

    /// The name this computer is to take, where it may still choose one.
    fn name(&mut self, ctx: &Ctx) -> Result<Option<MachineName>, ()> {
        let (_, fixed) = name_here(ctx);
        if fixed {
            return Ok(None);
        }
        let typed = self.form.text("name");
        if typed.is_empty() {
            return Ok(None);
        }
        match MachineName::try_from(typed) {
            Ok(name) => Ok(Some(name)),
            Err(error) => {
                self.form.wrong("name", error.to_string());
                Err(())
            }
        }
    }

    fn send(&mut self, ctx: &Ctx) -> Act {
        let words = &ctx.words;
        match self.joining {
            Joining::Password => {
                let opening = self.form.text("way") == "open";
                let Some((account, password)) = self.credentials(ctx, opening) else { return Act::Stay };
                let Ok(name) = self.name(ctx) else { return Act::Stay };
                let hub = self.form.text("hub");
                self.form.working(ctx);
                Act::Ask(Ask::new(move |world| async move {
                    let joined = async {
                        let addresses = fastctx_client::hub_addresses(&hub).await?;
                        let logged = if opening {
                            world.open_account(addresses, account, password, true, name).await
                        } else {
                            world.login(addresses, account, password, true, name).await
                        };
                        let (hub, name, account) = logged.map_err(|error| error.to_string())?;
                        let kept = crate::feed::keep_connected(&world).await;
                        Ok((hub.to_string(), name.to_string(), account.to_string(), kept))
                    };
                    Came::Joined(joined.await)
                }))
            }
            Joining::Token => {
                let token = self.form.text("token");
                let Ok(name) = self.name(ctx) else { return Act::Stay };
                // The code is read first; joined once what it lets in is seen.
                match &self.peeked {
                    Some((peeked, Some(peek))) if *peeked == token && peek.refused.is_none() => {
                        self.form.working(ctx);
                        Act::Ask(Ask::new(move |world| async move {
                            let joined = async {
                                let (hub, name, account) =
                                    world.login_with_token(token, name).await.map_err(|error| error.to_string())?;
                                let kept = crate::feed::keep_connected(&world).await;
                                Ok((hub.to_string(), name.to_string(), account.to_string(), kept))
                            };
                            Came::Joined(joined.await)
                        }))
                    }
                    Some((peeked, None)) if *peeked == token => {
                        // An older hub tells nothing before: the code is used as it is.
                        self.form.working(ctx);
                        Act::Ask(Ask::new(move |world| async move {
                            let joined = async {
                                let (hub, name, account) =
                                    world.login_with_token(token, name).await.map_err(|error| error.to_string())?;
                                let kept = crate::feed::keep_connected(&world).await;
                                Ok((hub.to_string(), name.to_string(), account.to_string(), kept))
                            };
                            Came::Joined(joined.await)
                        }))
                    }
                    _ => {
                        self.form.working(ctx);
                        Act::Ask(Ask::new(move |world| async move {
                            Came::Peeked(world.peek_token(token).await.map_err(|error| error.to_string()))
                        }))
                    }
                }
            }
            Joining::Found => {
                let network = self.form.text("network");
                if let Err(error) = fastctx_types::HubName::try_from(network.clone()) {
                    self.form.wrong("network", error.to_string());
                    return Act::Stay;
                }
                let Ok(admin) = AccountName::try_from(self.form.text("admin")) else {
                    self.form.wrong("admin", words.join_account_hint());
                    return Act::Stay;
                };
                let mut public = Vec::new();
                for part in self.form.text("public").split([',', ' ']).filter(|part| !part.is_empty()) {
                    match part.parse::<std::net::SocketAddr>() {
                        Ok(at) if at.port() != 0 => public.push(at),
                        _ => {
                            self.form.wrong("public", words.join_public_hint());
                            return Act::Stay;
                        }
                    }
                }
                if public.is_empty() {
                    self.form.wrong("public", words.join_public_hint());
                    return Act::Stay;
                }
                // The installed program may still have an older CLI.
                let program = match std::env::current_exe() {
                    Ok(program) => program,
                    Err(error) => {
                        self.form.failed(error.to_string());
                        return Act::Stay;
                    }
                };
                let mut args = vec![
                    "hub".to_string(),
                    "init".into(),
                    "--resume".into(),
                    "--name".into(),
                    network.clone(),
                    "--admin".into(),
                    admin.to_string(),
                ];
                for at in &public {
                    args.extend(["--public".to_string(), at.to_string()]);
                }
                let service = self.form.on("service");
                if service {
                    args.push("--service".into());
                }
                let port = public[0].port();
                self.founded = Some((format!("127.0.0.1:{port}"), admin, service));
                Act::HandOver(HostCommand { hold: None, program, args, env: Vec::new() })
            }
        }
    }
}

impl View for JoinPage {
    fn typing(&self) -> bool {
        self.result.is_none()
    }

    fn paste(&mut self, _ctx: &Ctx, pasted: String) -> Act {
        if self.result.is_none() {
            self.form.paste(&pasted);
        }
        Act::Stay
    }

    fn got(&mut self, ctx: &Ctx, got: Got) -> Act {
        let words = &ctx.words;
        let look = &ctx.look;
        let got = match got.downcast::<Returned>() {
            // The password is entered only at the login step.
            Ok(returned) => {
                match (returned.0, self.founded.take()) {
                    (Ok(Some(0)), Some((address, admin, service))) => {
                        self.joining = Joining::Password;
                        self.form = Self::form(ctx, Joining::Password, Some((address, admin)));
                        self.form.hint_at("password", words.join_founded(service));
                    }
                    (Ok(code), _) => self.form.failed(words.join_found_failed(code)),
                    (Err(why), _) => self.form.failed(why),
                }
                return Act::Stay;
            }
            Err(got) => got,
        };
        let Ok(came) = got.downcast::<Came>() else { return Act::Stay };
        match *came {
            Came::Joined(Ok((hub, name, account, kept))) => {
                let (said, role) = match &kept {
                    Ok(kept) => (words.kept(kept), Role::Muted),
                    Err(why) => (words.not_kept(why), Role::Caution),
                };
                self.result = Some(vec![
                    Line::from(Span::styled(words.logged_in(&hub, &name, &account), look.text(Role::Text))),
                    Line::from(Span::styled(said, look.text(role))),
                ]);
            }
            Came::Joined(Err(why)) => self.form.failed(words.join_problem(&why)),
            Came::Peeked(Ok(peek)) => {
                let token = self.form.text("token");
                match &peek {
                    Some(peek) => match &peek.refused {
                        Some(refused) => self.form.failed(words.join_unfit(refused)),
                        None => {
                            self.form.say(words.join_peeked(peek, ctx.now));
                            self.form.finish_as(words.join_go());
                        }
                    },
                    None => {
                        self.form.say(words.join_peek_none());
                        self.form.finish_as(words.join_go());
                    }
                }
                self.peeked = Some((token, peek));
            }
            Came::Peeked(Err(why)) => self.form.failed(words.join_problem(&why)),
        }
        Act::Stay
    }

    fn key(&mut self, ctx: &Ctx, key: KeyEvent) -> Act {
        if self.result.is_some() {
            return match key.code {
                KeyCode::Esc | KeyCode::Enter | KeyCode::Backspace => Act::Back,
                _ => Act::Stay,
            };
        }
        match self.form.key(ctx, &key) {
            Formed::Nothing => Act::Stay,
            Formed::Left => Act::Back,
            Formed::Send => self.send(ctx),
        }
    }

    fn draw(&mut self, ctx: &Ctx, frame: &mut Frame, area: Rect) {
        let words = &ctx.words;
        let crumbs = vec![words.me().to_string()];
        match &self.result {
            Some(lines) => {
                let rows = lines.iter().cloned().map(Row::new).collect();
                let page = Sheet {
                    place: None,
                    crumbs: [crumbs, vec![words.me_join_title().to_string()]].concat(),
                    right: Line::default(),
                    rows,
                    keys: vec![("Enter", words.kit_back())],
                    note: None,
                };
                crate::pages::sheet(ctx, frame, area, &page, &mut self.list);
            }
            None => self.form.draw_page(ctx, frame, area, &crumbs, None),
        }
    }
}
