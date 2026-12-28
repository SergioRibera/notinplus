//! The person at the window: the questions of other apps, and what those
//! apps did.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, Mutex, PoisonError};

use freya::prelude::*;
use istmo_app_actions::{About, Access, Answer, Asker, BoxFuture, Offer, Question};
use notin_i18n::tr;
use notin_ui_kit::{
    Button, Checkbox, Group, ListRow, ModalController, Sheet, SheetFooter, Text, TextRole, Toast,
    ToastTone, Toasts, Trailing,
};

use super::before;
use crate::library::ItemId;

static IS_OPEN: AtomicBool = AtomicBool::new(false);

/// Whether this process has a window that listens.
pub(super) fn is_open() -> bool {
    IS_OPEN.load(Ordering::Acquire)
}

/// Something another app did.
#[derive(Clone, Debug)]
pub(super) enum Edit {
    Created {
        item: ItemId,
        name: String,
        client: String,
    },
    Changed {
        item: ItemId,
        name: String,
        client: String,
        /// How it was before is kept since this change.
        first: bool,
    },
    Trashed {
        name: String,
        client: String,
        batch: u64,
    },
    /// Folders, names, tags or links.
    Organized,
}

/// Tells the person at the window, or syncs when there is none.
pub(super) fn tell(edit: Edit) {
    if is_open() {
        let _ = EDITS.0.send(edit);
        return;
    }
    super::start::sync_later(match edit {
        Edit::Created { item, .. } | Edit::Changed { item, .. } => Some(item),
        Edit::Trashed { .. } | Edit::Organized => None,
    });
}

type Channel<T> = (flume::Sender<T>, flume::Receiver<T>);

static EDITS: LazyLock<Channel<Edit>> = LazyLock::new(flume::unbounded);
static QUESTIONS: LazyLock<Channel<Asked>> = LazyLock::new(flume::unbounded);

/// A question and where its answer goes.
#[derive(Debug)]
struct Asked {
    question: Question,
    answer: flume::Sender<Answer>,
    /// Disconnected once nobody waits for the answer.
    gone: flume::Receiver<()>,
}

/// Asks in the window of this process.
#[derive(Clone, Copy, Debug)]
pub(super) struct Window;

impl Asker for Window {
    fn ask(&self, question: Question) -> BoxFuture<'_, Answer> {
        Box::pin(async move {
            if !is_open() {
                return Answer::No;
            }
            let (answer, answered) = flume::bounded(1);
            let (_waiting, gone) = flume::bounded(0);
            let asked = Asked {
                question,
                answer,
                gone,
            };
            if QUESTIONS.0.send(asked).is_err() {
                return Answer::No;
            }
            answered.recv_async().await.unwrap_or(Answer::No)
        })
    }
}

/// The window, until the tasks that listen end with it. A phone may keep the
/// process.
struct Open;

impl Open {
    fn new() -> Self {
        IS_OPEN.store(true, Ordering::Release);
        Self
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        IS_OPEN.store(false, Ordering::Release);
    }
}

/// A question in one text, for a system that shows it by itself.
pub(super) fn question_text(question: &Question) -> String {
    let client = short(&question.client);
    let (title, what) = match &question.about {
        About::Run { title, .. } => (
            tr!("app-actions-ask-run", "client" => client),
            title.as_str(),
        ),
        About::Access { offers, .. } => {
            let first = offers.first();
            let what = first.map_or("", |offer| offer.title.as_str());
            let title = if first.is_some_and(|offer| offer.access == Access::Change) {
                tr!("app-actions-ask-change", "client" => client)
            } else {
                tr!("app-actions-ask-read", "client" => client)
            };
            (title, what)
        }
        _ => return client,
    };
    format!("{title}: {what}")
}

/// Asks and tells from now on, for as long as the window is open.
pub(crate) fn listen() {
    let open = Open::new();
    spawn_in_window(traced!("task::app_actions::edits", async move {
        let _open = open;
        while let Ok(edit) = EDITS.1.recv_async().await {
            show(edit);
        }
    }));
    spawn_in_window(traced!("task::app_actions::questions", async move {
        while let Ok(asked) = QUESTIONS.1.recv_async().await {
            if !asked.gone.is_disconnected() {
                ask(asked).await;
            }
        }
    }));
}

fn show(edit: Edit) {
    let toast = match edit {
        Edit::Created { item, name, client } => {
            Toast::new(tr!("app-actions-created", "client" => client, "name" => name))
                .action(tr!("common-open"), move |()| crate::flows::open(item))
        }
        Edit::Changed {
            item,
            name,
            client,
            first: true,
        } => Toast::new(tr!("app-actions-changed", "client" => client, "name" => name))
            .action(tr!("app-actions-go-back"), move |()| go_back(item)),
        Edit::Trashed {
            name,
            client,
            batch,
        } => Toast::new(tr!("app-actions-trashed", "client" => client, "name" => name))
            .tone(ToastTone::Trash)
            .action(tr!("flows-undo"), move |()| {
                crate::state::edit(crate::state::LibraryEdit::Restore, async move |lib| {
                    lib.restore_batch(batch).await.map(drop)
                });
            }),
        Edit::Changed { first: false, .. } | Edit::Organized => return,
    };
    Toasts::get().show(toast);
}

/// Puts the note back as it was before other apps, and says how it went.
pub(crate) fn go_back(item: ItemId) {
    let toast = if before::restore(item) {
        Toast::new(tr!("app-actions-went-back"))
    } else {
        Toast::new(tr!("app-actions-cannot-go-back")).tone(ToastTone::Error)
    };
    Toasts::get().show(toast);
}

/// The name a client gives itself, short enough for a title.
fn short(client: &str) -> String {
    const LONGEST: usize = 40;
    let name: String = client
        .chars()
        .filter(|c| !c.is_control())
        .take(LONGEST)
        .collect();
    if name.trim().is_empty() {
        tr!("app-actions-someone")
    } else {
        name
    }
}

async fn ask(asked: Asked) {
    // The system decides whether it comes forward or only blinks.
    Platform::get().focus_window(Platform::window_id());
    let Asked {
        question,
        answer,
        gone,
    } = asked;
    // Leaving the question without an answer drops this, which is a no.
    let answer = Reply::new(answer);
    let client = short(&question.client);
    let sheet = match question.about {
        About::Access { offers, multiple } => {
            access_sheet(&client, offers, multiple, question.can_remember, &answer)
        }
        About::Run { title, arguments } => run_sheet(&client, title, arguments, &answer),
        // Something this version does not know how to ask.
        _ => return,
    };
    let (closed, on_close) = flume::bounded::<()>(1);
    sheet
        .on_close(move |()| {
            let _ = closed.try_send(());
        })
        .push();
    let depth = ModalController::get().depth();
    let is_gone = async {
        // Nothing is ever sent: it ends when the other side leaves.
        let _ = gone.recv_async().await;
        true
    };
    let is_closed = async {
        let _ = on_close.recv_async().await;
        false
    };
    if futures_lite::future::or(is_closed, is_gone).await && ModalController::get().depth() == depth
    {
        ModalController::get().close();
    }
    answer.leave();
}

/// Where the buttons of a question put the answer.
#[derive(Clone)]
struct Reply(std::sync::Arc<Mutex<Option<flume::Sender<Answer>>>>);

impl PartialEq for Reply {
    fn eq(&self, other: &Self) -> bool {
        std::sync::Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Reply {
    fn new(sender: flume::Sender<Answer>) -> Self {
        Self(std::sync::Arc::new(Mutex::new(Some(sender))))
    }

    fn take(&self) -> Option<flume::Sender<Answer>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).take()
    }

    fn give(&self, answer: Answer) {
        if let Some(sender) = self.take() {
            let _ = sender.send(answer);
        }
        ModalController::get().close();
    }

    fn leave(&self) {
        drop(self.take());
    }
}

fn access_sheet(
    client: &str,
    offers: Vec<Offer>,
    multiple: bool,
    can_remember: bool,
    reply: &Reply,
) -> Sheet {
    let changes = offers.iter().any(|offer| offer.access == Access::Change);
    let chosen = State::create_in_scope(if multiple { Vec::new() } else { vec![0] }, ScopeId::ROOT);
    Sheet::titled(if changes {
        tr!("app-actions-ask-change", "client" => client)
    } else {
        tr!("app-actions-ask-read", "client" => client)
    })
    .subtitle(tr!("app-actions-ask-hint"))
    .child(Choices {
        offers,
        multiple,
        chosen,
    })
    .footer(AccessButtons {
        chosen,
        can_remember,
        reply: reply.clone(),
    })
}

fn run_sheet(client: &str, title: String, arguments: String, reply: &Reply) -> Sheet {
    let (no, yes) = (reply.clone(), reply.clone());
    Sheet::titled(tr!("app-actions-ask-run", "client" => client))
        .subtitle(title)
        .child(Text::new(arguments).role(TextRole::Meta))
        .footer(SheetFooter::new([
            Button::new(tr!("app-actions-deny"))
                .ghost()
                .on_press(move |_| no.give(Answer::No))
                .into_element(),
            Button::new(tr!("app-actions-allow-once"))
                .danger()
                .on_press(move |_| yes.give(Answer::Once(Vec::new())))
                .into_element(),
        ]))
}

/// What the client may be given.
#[derive(Clone, PartialEq)]
struct Choices {
    offers: Vec<Offer>,
    multiple: bool,
    chosen: State<Vec<usize>>,
}

impl Component for Choices {
    fn render(&self) -> impl IntoElement {
        let multiple = self.multiple;
        let rows = self.offers.iter().enumerate().map(|(at, offer)| {
            let mut chosen = self.chosen;
            let is_chosen = chosen.read().contains(&at);
            let mut choose = move || {
                let mut now = chosen.write();
                if !multiple {
                    *now = vec![at];
                } else if is_chosen {
                    now.retain(|other| *other != at);
                } else {
                    now.push(at);
                }
            };
            ListRow::new(offer.title.clone())
                .selected(is_chosen)
                .trailing(Trailing::Element(
                    Checkbox::new(is_chosen)
                        .on_toggle(move |_| choose())
                        .into_element(),
                ))
                .on_press(move |_| choose())
                .into_element()
        });
        Group::default().children(rows)
    }
}

#[derive(Clone, PartialEq)]
struct AccessButtons {
    chosen: State<Vec<usize>>,
    can_remember: bool,
    reply: Reply,
}

impl Component for AccessButtons {
    fn render(&self) -> impl IntoElement {
        let chosen = self.chosen;
        let any = !chosen.read().is_empty();
        let (no, once, always) = (self.reply.clone(), self.reply.clone(), self.reply.clone());
        let mut buttons = vec![
            Button::new(tr!("app-actions-deny"))
                .ghost()
                .on_press(move |_| no.give(Answer::No))
                .into_element(),
            Button::new(tr!("app-actions-allow-once"))
                .tonal()
                .enabled(any)
                .on_press(move |_| once.give(Answer::Once(chosen.peek().clone())))
                .into_element(),
        ];
        if self.can_remember {
            buttons.push(
                Button::new(tr!("app-actions-allow-always"))
                    .primary()
                    .enabled(any)
                    .on_press(move |_| always.give(Answer::Always(chosen.peek().clone())))
                    .into_element(),
            );
        }
        SheetFooter::new(buttons)
    }
}
