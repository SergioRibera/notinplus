//! The exchange itself.
//!
//! Each side periodically announces what it has; the other answers
//! with whatever the announcer is missing. Nothing is assumed
//! delivered: a lost answer is simply re-sent after the next
//! announcement, and every import is idempotent.

use std::cell::RefCell;
use std::collections::HashMap;
use std::time::{Duration, Instant};

use crate::error::SyncError;
use crate::identity::DeviceId;
use crate::replica::{Blob, BlobHead, BlobKey, BlobKind, DocId, Replica, Scope, Version};

/// Bumped whenever [`Message`] changes shape.
pub const PROTOCOL_VERSION: u16 = 6;

/// One unit of the exchange.
#[derive(wincode::SchemaWrite, wincode::SchemaRead, Clone, PartialEq, Eq, Debug)]
pub enum Message {
    /// "This is what I have." Sent at the start of every round.
    Inventory {
        docs: Vec<(DocId, Version)>,
        blobs: Vec<BlobHead>,
    },
    /// Changes the receiver's announced version lacks.
    DocUpdates { doc: DocId, bytes: Vec<u8> },
    /// A document the receiver did not announce at all.
    DocSnapshot { doc: DocId, bytes: Vec<u8> },
    /// Blobs newer than the receiver's announced heads.
    Blobs(Vec<Blob>),
}

#[derive(wincode::SchemaWrite, wincode::SchemaRead)]
pub(crate) struct Framed {
    version: u16,
    message: Message,
}

impl Message {
    /// Wire bytes, prefixed with [`PROTOCOL_VERSION`].
    #[cfg_attr(feature = "sismo", sismo::function("sync::message::encode"))]
    pub fn to_bytes<E>(&self) -> Result<Vec<u8>, SyncError<E>> {
        istmo_core::codec::encode(&Framed {
            version: PROTOCOL_VERSION,
            message: self.clone(),
        })
        .map_err(|err| SyncError::Codec(err.to_string()))
    }

    /// Reverse of [`Self::to_bytes`].
    #[cfg_attr(feature = "sismo", sismo::function("sync::message::decode"))]
    pub fn from_bytes<E>(bytes: &[u8]) -> Result<Self, SyncError<E>> {
        let framed: Framed = crate::decode(bytes, crate::cap::PAYLOAD)
            .map_err(|err| SyncError::Codec(err.to_string()))?;
        if framed.version != PROTOCOL_VERSION {
            return Err(SyncError::Version(framed.version));
        }
        Ok(framed.message)
    }
}

/// How one document stands against the peers heard from.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DocStatus {
    /// No peer has announced this document yet.
    Unknown,
    /// Every peer heard from announced the same version held here.
    Synced,
    /// At least one peer is at a different version.
    Pending,
}

/// The messages carrying `blobs`: the small ones first and together, then
/// each big one alone, the smallest first.
fn in_messages(blobs: Vec<Blob>) -> Vec<Message> {
    let (small, mut big): (Vec<Blob>, Vec<Blob>) = blobs
        .into_iter()
        .partition(|blob| blob.bytes.len() <= SMALL_BLOB);
    big.sort_by_key(|blob| blob.bytes.len());
    let mut out = Vec::new();
    let mut batch = Vec::new();
    let mut held = 0;
    for blob in small {
        if held + blob.bytes.len() > SMALL_BATCH {
            out.push(Message::Blobs(std::mem::take(&mut batch)));
            held = 0;
        }
        held += blob.bytes.len();
        batch.push(blob);
    }
    if !batch.is_empty() {
        out.push(Message::Blobs(batch));
    }
    out.extend(big.into_iter().map(|blob| Message::Blobs(vec![blob])));
    out
}

/// What applying one message did.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Handled {
    /// Messages to send back to the peer.
    pub replies: Vec<Message>,
    /// Documents that received new content.
    pub imported: Vec<DocId>,
    /// Blobs that were replaced by a newer copy.
    pub merged: Vec<BlobKey>,
}

/// The last inventory a peer announced.
#[derive(Debug, Default)]
struct Heard {
    docs: HashMap<DocId, Version>,
    blobs: HashMap<BlobKey, u64>,
    /// What we answered its announcement with, so a push of a later
    /// edit builds on it. Not proof it arrived, so not part of status.
    sent: HashMap<DocId, Version>,
}

/// Blobs up to this size travel together, away from the bigger ones: a
/// message lands whole or not at all, and a file must not hold back the
/// records sent with it.
const SMALL_BLOB: usize = 64 * 1024;
/// Bytes of small blobs one message takes.
const SMALL_BATCH: usize = 128 * 1024;
/// How slow a link may be before a big blob is sent again without word
/// of it, in bytes a second, on top of [`FLIGHT_GRACE`].
const SLOWEST_LINK: u64 = 100 * 1024;
const FLIGHT_GRACE: Duration = Duration::from_secs(30);

/// A big blob on its way to a peer.
#[derive(Clone, Copy, Debug)]
struct Flight {
    updated_at: u64,
    /// When it counts as lost.
    due: Instant,
}

/// One side of an exchange over one [`Scope`].
#[derive(Debug)]
pub struct SyncEngine<R> {
    replica: R,
    scope: Scope,
    heard: HashMap<DeviceId, Heard>,
    /// Big blobs sent and not announced back yet: a round comes more
    /// often than a slow link takes to carry them.
    flights: RefCell<HashMap<DeviceId, HashMap<BlobKey, Flight>>>,
}

impl<R: Replica> SyncEngine<R> {
    #[must_use]
    pub fn new(replica: R, scope: Scope) -> Self {
        Self {
            replica,
            scope,
            heard: HashMap::new(),
            flights: RefCell::default(),
        }
    }

    #[must_use]
    pub const fn replica(&self) -> &R {
        &self.replica
    }

    pub const fn replica_mut(&mut self) -> &mut R {
        &mut self.replica
    }

    #[must_use]
    pub const fn scope(&self) -> &Scope {
        &self.scope
    }

    pub fn set_scope(&mut self, scope: Scope) {
        self.scope = scope;
    }

    /// Forget everything heard from `peer`.
    pub fn forget_peer(&mut self, peer: DeviceId) {
        self.heard.remove(&peer);
        self.flights.get_mut().remove(&peer);
    }

    /// The announcement that opens a round.
    #[must_use]
    #[cfg_attr(feature = "sismo", sismo::function("sync::engine::inventory"))]
    pub fn inventory(&self) -> Message {
        let docs = self
            .replica
            .docs()
            .into_iter()
            .filter(|(doc, _)| self.scope.covers_doc(*doc))
            .collect();
        let blobs = self
            .replica
            .blob_heads()
            .into_iter()
            .filter(|head| self.scope.covers_blob(head.key()))
            .collect();
        Message::Inventory { docs, blobs }
    }

    /// Apply a message from `peer`.
    #[cfg_attr(feature = "sismo", sismo::function("sync::engine::handle"))]
    pub fn handle(
        &mut self,
        peer: DeviceId,
        message: Message,
    ) -> Result<Handled, SyncError<R::Error>> {
        let mut handled = Handled::default();
        match message {
            Message::Inventory { docs, blobs } => {
                #[cfg(feature = "sismo")]
                {
                    sismo::counter!("sync.in.inventory_docs", docs.len());
                    sismo::counter!("sync.in.inventory_blobs", blobs.len());
                }
                handled.replies = self.answer_inventory(peer, docs, &blobs)?;
            }
            Message::DocUpdates { doc, bytes } | Message::DocSnapshot { doc, bytes } => {
                #[cfg(feature = "sismo")]
                sismo::counter!("sync.in.doc_bytes", bytes.len());
                if self.scope.covers_doc(doc) {
                    self.replica
                        .doc_import(doc, &bytes)
                        .map_err(SyncError::Replica)?;
                    handled.imported.push(doc);
                }
            }
            Message::Blobs(blobs) => {
                #[cfg(feature = "sismo")]
                sismo::counter!("sync.in.blobs", blobs.len());
                for blob in blobs {
                    let key = blob.head.key();
                    if self.scope.covers_blob(key)
                        && self.replica.blob_merge(blob).map_err(SyncError::Replica)?
                    {
                        handled.merged.push(key);
                    }
                }
            }
        }
        Ok(handled)
    }

    #[cfg_attr(feature = "sismo", sismo::function("sync::engine::answer_inventory"))]
    fn answer_inventory(
        &mut self,
        peer: DeviceId,
        remote_docs: Vec<(DocId, Version)>,
        remote_blobs: &[BlobHead],
    ) -> Result<Vec<Message>, SyncError<R::Error>> {
        self.heard.insert(
            peer,
            Heard {
                docs: remote_docs.into_iter().collect(),
                blobs: remote_blobs
                    .iter()
                    .map(|h| (h.key(), h.updated_at))
                    .collect(),
                sent: HashMap::new(),
            },
        );
        let (out, sent) = self.lacking(peer)?;
        // What goes out now is what the peer holds next, so a push of a
        // later edit builds on it instead of waiting for another round.
        if let Some(heard) = self.heard.get_mut(&peer) {
            heard.sent.extend(sent);
        }
        Ok(out)
    }

    /// Everything `peer` lacks according to its last announcement.
    /// Empty when the peer never announced. Send after local edits so
    /// they land without waiting for the peer's next round.
    #[cfg_attr(feature = "sismo", sismo::function("sync::engine::push_for"))]
    pub fn push_for(&self, peer: DeviceId) -> Result<Vec<Message>, SyncError<R::Error>> {
        self.lacking(peer).map(|(out, _)| out)
    }

    /// [`Self::push_for`], with the version each document had when read
    /// for it: never newer than what goes out, even while edits land.
    #[allow(
        clippy::type_complexity,
        reason = "a private pair of what goes and what it held"
    )]
    fn lacking(
        &self,
        peer: DeviceId,
    ) -> Result<(Vec<Message>, Vec<(DocId, Version)>), SyncError<R::Error>> {
        let Some(heard) = self.heard.get(&peer) else {
            return Ok((Vec::new(), Vec::new()));
        };
        let now = Instant::now();
        let mut out = Vec::new();
        let mut sent = Vec::new();
        let remote = &heard.docs;
        for (doc, local) in self.replica.docs() {
            if !self.scope.covers_doc(doc) {
                continue;
            }
            match remote.get(&doc) {
                Some(theirs) if R::same_version(theirs, &local) => {}
                Some(theirs) => match self.replica.doc_updates_since(doc, theirs) {
                    Ok(bytes) if bytes.is_empty() => {}
                    Ok(bytes) => {
                        out.push(Message::DocUpdates { doc, bytes });
                        sent.push((doc, local));
                    }
                    // A version this replica can no longer diff against
                    // (history trimmed, foreign marker): the whole document
                    // still gets the peer there.
                    Err(_) => {
                        let bytes = self.replica.doc_snapshot(doc).map_err(SyncError::Replica)?;
                        out.push(Message::DocSnapshot { doc, bytes });
                        sent.push((doc, local));
                    }
                },
                None => {
                    let bytes = self.replica.doc_snapshot(doc).map_err(SyncError::Replica)?;
                    out.push(Message::DocSnapshot { doc, bytes });
                    sent.push((doc, local));
                }
            }
        }
        let theirs = &heard.blobs;
        let newer: Vec<BlobKey> = self
            .replica
            .blob_heads()
            .into_iter()
            .filter(|head| self.scope.covers_blob(head.key()))
            .filter(|head| theirs.get(&head.key()).is_none_or(|&t| t < head.updated_at))
            .filter(|head| !self.in_flight(peer, head, now))
            .map(|head| head.key())
            .collect();
        #[cfg(feature = "sismo")]
        {
            sismo::counter!("sync.out.round_docs", out.len());
            sismo::counter!("sync.out.round_blobs", newer.len());
        }
        if !newer.is_empty() {
            let blobs = self.replica.blobs(&newer);
            self.take_off(peer, &blobs, now);
            out.extend(in_messages(blobs));
        }
        Ok((out, sent))
    }

    /// Whether this version of a blob is still on its way to `peer`.
    fn in_flight(&self, peer: DeviceId, head: &BlobHead, now: Instant) -> bool {
        self.flights
            .borrow()
            .get(&peer)
            .and_then(|flights| flights.get(&head.key()))
            .is_some_and(|flight| flight.updated_at == head.updated_at && now < flight.due)
    }

    /// Note the big ones among `blobs` as on their way to `peer`. They
    /// leave one after another, so each waits for those ahead of it.
    fn take_off(&self, peer: DeviceId, blobs: &[Blob], now: Instant) {
        let mut flights = self.flights.borrow_mut();
        let flights = flights.entry(peer).or_default();
        flights.retain(|_, flight| now < flight.due);
        let mut big: Vec<&Blob> = blobs
            .iter()
            .filter(|blob| blob.bytes.len() > SMALL_BLOB)
            .collect();
        big.sort_by_key(|blob| blob.bytes.len());
        let mut due = flights
            .values()
            .map(|flight| flight.due)
            .max()
            .unwrap_or(now + FLIGHT_GRACE);
        for blob in big {
            due += Duration::from_secs(blob.bytes.len() as u64 / SLOWEST_LINK);
            flights.insert(
                blob.head.key(),
                Flight {
                    updated_at: blob.head.updated_at,
                    due,
                },
            );
        }
    }

    /// New changes of `doc` for `peer` since what it last announced, and
    /// a note that it now holds them, so a burst of edits does not resend
    /// the same bytes; the whole document when `peer` announced without
    /// it. `None` before `peer` announced anything (the first round
    /// covers it) or when it already has everything.
    ///
    /// # Errors
    /// Replica failure while exporting.
    #[cfg_attr(feature = "sismo", sismo::function("sync::engine::push_doc"))]
    pub fn push_doc(
        &mut self,
        peer: DeviceId,
        doc: DocId,
    ) -> Result<Option<Message>, SyncError<R::Error>> {
        if !self.scope.covers_doc(doc) {
            return Ok(None);
        }
        let Some(heard) = self.heard.get(&peer) else {
            return Ok(None);
        };
        let theirs = heard
            .sent
            .get(&doc)
            .or_else(|| heard.docs.get(&doc))
            .cloned();
        let Some(mine) = self.replica.doc_version(doc) else {
            return Ok(None);
        };
        if theirs.as_ref().is_some_and(|t| R::same_version(t, &mine)) {
            return Ok(None);
        }
        let snapshot = |engine: &Self| {
            engine
                .replica
                .doc_snapshot(doc)
                .map(|bytes| Message::DocSnapshot { doc, bytes })
                .map_err(SyncError::Replica)
        };
        let message = match theirs.map(|t| self.replica.doc_updates_since(doc, &t)) {
            Some(Ok(bytes)) if bytes.is_empty() => return Ok(None),
            Some(Ok(bytes)) => Message::DocUpdates { doc, bytes },
            // A document it has never heard of goes whole, as a round
            // would send it, instead of waiting for the next one.
            None | Some(Err(_)) => snapshot(self)?,
        };
        if let Some(heard) = self.heard.get_mut(&peer) {
            heard.sent.remove(&doc);
            heard.docs.insert(doc, mine);
        }
        Ok(Some(message))
    }

    /// The blob under `key` for `peer` when it announced an older one,
    /// and a note that it now holds this one. `None` when `peer` never
    /// announced or already has it.
    ///
    /// # Errors
    /// Replica failure while reading.
    #[cfg_attr(feature = "sismo", sismo::function("sync::engine::push_blob"))]
    pub fn push_blob(
        &mut self,
        peer: DeviceId,
        key: BlobKey,
    ) -> Result<Option<Message>, SyncError<R::Error>> {
        if !self.scope.covers_blob(key) || !self.heard.contains_key(&peer) {
            return Ok(None);
        }
        let Some(head) = self
            .replica
            .blob_heads()
            .into_iter()
            .find(|h| h.key() == key)
        else {
            return Ok(None);
        };
        let stale = self
            .heard
            .get(&peer)
            .and_then(|h| h.blobs.get(&key))
            .is_none_or(|&theirs| theirs < head.updated_at);
        if !stale {
            return Ok(None);
        }
        let blobs = self.replica.blobs(&[key]);
        if blobs.is_empty() {
            return Ok(None);
        }
        if let Some(heard) = self.heard.get_mut(&peer) {
            heard.blobs.insert(key, head.updated_at);
        }
        Ok(Some(Message::Blobs(blobs)))
    }

    /// Whether a peer announced a file (attachment or asset) newer than
    /// the one held here: big ones arrive in parts and take a while.
    #[must_use]
    #[cfg_attr(feature = "sismo", sismo::function("sync::engine::files_pending"))]
    pub fn files_pending(&self) -> bool {
        let wanted: Vec<(BlobKey, u64)> = self
            .heard
            .values()
            .flat_map(|heard| heard.blobs.iter())
            .filter(|(key, _)| {
                matches!(key.kind, BlobKind::Attachment | BlobKind::Asset)
                    && self.scope.covers_blob(**key)
            })
            .map(|(key, at)| (*key, *at))
            .collect();
        #[cfg(feature = "sismo")]
        sismo::counter!("sync.files_wanted", wanted.len());
        if wanted.is_empty() {
            return false;
        }
        let local: HashMap<BlobKey, u64> = self
            .replica
            .blob_heads()
            .into_iter()
            .map(|head| (head.key(), head.updated_at))
            .collect();
        wanted
            .iter()
            .any(|(key, theirs)| local.get(key).is_none_or(|ours| ours < theirs))
    }

    /// Where `doc` stands against every peer heard from.
    #[must_use]
    #[cfg_attr(feature = "sismo", sismo::function("sync::engine::status"))]
    pub fn status(&self, doc: DocId) -> DocStatus {
        let Some(local) = self.replica.doc_version(doc) else {
            return DocStatus::Unknown;
        };
        let mut heard_any = false;
        for heard in self.heard.values() {
            let Some(theirs) = heard.docs.get(&doc) else {
                continue;
            };
            heard_any = true;
            if !R::same_version(theirs, &local) {
                return DocStatus::Pending;
            }
        }
        if heard_any {
            DocStatus::Synced
        } else {
            DocStatus::Unknown
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::convert::Infallible;

    use super::*;
    use crate::replica::BlobKind;
    use crate::testing::{MemReplica, encode};

    const A: DeviceId = DeviceId([1; 32]);
    const B: DeviceId = DeviceId([2; 32]);
    const D1: DocId = DocId([1; 16]);
    const D2: DocId = DocId([2; 16]);

    /// One full round: both announce, both answer, both apply.
    fn round(a: &mut SyncEngine<MemReplica>, b: &mut SyncEngine<MemReplica>) {
        let from_a = a.inventory();
        let from_b = b.inventory();
        let wire = |m: &Message| {
            Message::from_bytes::<Infallible>(&m.to_bytes::<Infallible>().unwrap()).unwrap()
        };
        for reply in b.handle(A, wire(&from_a)).unwrap().replies {
            assert!(a.handle(B, wire(&reply)).unwrap().replies.is_empty());
        }
        for reply in a.handle(B, wire(&from_b)).unwrap().replies {
            assert!(b.handle(A, wire(&reply)).unwrap().replies.is_empty());
        }
    }

    fn marks(engine: &SyncEngine<MemReplica>, doc: DocId) -> Vec<(u64, u64)> {
        engine.replica().docs[&doc].iter().copied().collect()
    }

    #[test]
    fn two_replicas_converge_after_one_round() {
        let mut a = SyncEngine::new(MemReplica::default(), Scope::All);
        let mut b = SyncEngine::new(MemReplica::default(), Scope::All);
        a.replica_mut().mark(D1, 1, 1);
        a.replica_mut().mark(D1, 1, 2);
        b.replica_mut().mark(D1, 2, 1);
        b.replica_mut().mark(D2, 2, 1);

        round(&mut a, &mut b);

        assert_eq!(marks(&a, D1), vec![(1, 1), (1, 2), (2, 1)]);
        assert_eq!(marks(&b, D1), marks(&a, D1));
        assert_eq!(marks(&a, D2), vec![(2, 1)]);
        assert_eq!(a.status(D1), DocStatus::Pending);
        round(&mut a, &mut b);
        assert_eq!(a.status(D1), DocStatus::Synced);
        assert_eq!(b.status(D2), DocStatus::Synced);
    }

    #[test]
    fn a_big_file_holds_back_no_record_and_goes_out_once() {
        let blob = |kind, id, updated_at, len| Blob {
            head: BlobHead {
                kind,
                id: [id; 16],
                updated_at,
                gone: false,
            },
            bytes: vec![id; len],
        };
        let kinds = |messages: &[Message]| -> Vec<Vec<BlobKind>> {
            messages
                .iter()
                .filter_map(|message| match message {
                    Message::Blobs(blobs) => Some(blobs.iter().map(|b| b.head.kind).collect()),
                    _ => None,
                })
                .collect()
        };
        let mut a = SyncEngine::new(MemReplica::default(), Scope::All);
        let b = SyncEngine::new(MemReplica::default(), Scope::All);
        for blob in [
            blob(BlobKind::Attachment, 1, 1, SMALL_BLOB + 1),
            blob(BlobKind::Item, 2, 1, 10),
            blob(BlobKind::Folder, 3, 1, 10),
        ] {
            a.replica_mut().blob_merge(blob).unwrap();
        }
        let replies = a.handle(B, b.inventory()).unwrap().replies;
        let sent = kinds(&replies);
        assert_eq!(sent.len(), 2);
        assert_eq!(sent[0].len(), 2, "the records leave first");
        assert_eq!(sent[1], [BlobKind::Attachment]);

        // Not announced back yet: the file is still on its way.
        let again = kinds(&a.push_for(B).unwrap());
        assert_eq!(again.len(), 1);
        assert!(!again[0].contains(&BlobKind::Attachment));

        // A newer copy goes out, and so does all of it on a new channel.
        a.replica_mut()
            .blob_merge(blob(BlobKind::Attachment, 1, 2, SMALL_BLOB + 1))
            .unwrap();
        assert_eq!(kinds(&a.push_for(B).unwrap()).len(), 2);
        a.forget_peer(B);
        let replies = a.handle(B, b.inventory()).unwrap().replies;
        assert_eq!(kinds(&replies).len(), 2);
    }

    #[test]
    fn a_document_made_after_the_round_is_pushed_whole() {
        let mut a = SyncEngine::new(MemReplica::default(), Scope::All);
        let mut b = SyncEngine::new(MemReplica::default(), Scope::All);
        a.replica_mut().mark(D1, 1, 1);
        round(&mut a, &mut b);
        assert!(a.push_doc(B, D2).unwrap().is_none(), "nothing there yet");
        a.replica_mut().mark(D2, 1, 1);
        let push = a
            .push_doc(B, D2)
            .unwrap()
            .expect("the new document goes out");
        assert!(matches!(push, Message::DocSnapshot { doc: D2, .. }));
        b.handle(A, push).unwrap();
        assert_eq!(marks(&b, D2), vec![(1, 1)]);
        // Then only what changes after it.
        a.replica_mut().mark(D2, 1, 2);
        let push = a.push_doc(B, D2).unwrap().expect("the next edit goes out");
        assert!(matches!(push, Message::DocUpdates { doc: D2, .. }));
        b.handle(A, push).unwrap();
        assert_eq!(marks(&b, D2), vec![(1, 1), (1, 2)]);
    }

    #[test]
    fn a_file_announced_but_not_yet_here_is_pending() {
        let mut a = SyncEngine::new(MemReplica::default(), Scope::All);
        let mut b = SyncEngine::new(MemReplica::default(), Scope::All);
        a.replica_mut()
            .put_blob(BlobKind::Attachment, 3, 10, "a big pdf");
        assert!(!b.files_pending());
        b.handle(A, a.inventory()).unwrap();
        assert!(b.files_pending());
        for reply in a.handle(B, b.inventory()).unwrap().replies {
            b.handle(A, reply).unwrap();
        }
        assert!(!b.files_pending());
        assert!(!a.files_pending(), "the side that has it waits for nothing");
    }

    #[test]
    fn nothing_is_sent_when_both_sides_agree() {
        let mut a = SyncEngine::new(MemReplica::default(), Scope::All);
        let mut b = SyncEngine::new(MemReplica::default(), Scope::All);
        a.replica_mut().mark(D1, 1, 1);
        b.replica_mut().mark(D1, 1, 1);
        let handled = b.handle(A, a.inventory()).unwrap();
        assert_eq!(handled, Handled::default());
    }

    #[test]
    fn lost_reply_is_repaired_by_the_next_round() {
        let mut a = SyncEngine::new(MemReplica::default(), Scope::All);
        let mut b = SyncEngine::new(MemReplica::default(), Scope::All);
        a.replica_mut().mark(D1, 1, 1);
        // B answers A's inventory but the reply never arrives.
        let _dropped = b.handle(A, a.inventory()).unwrap();
        // A answers B's inventory; B has nothing yet so it gets a snapshot.
        for reply in a.handle(B, b.inventory()).unwrap().replies {
            assert_eq!(b.handle(A, reply).unwrap().imported, vec![D1]);
        }
        assert_eq!(marks(&b, D1), vec![(1, 1)]);
        round(&mut a, &mut b);
        assert_eq!(a.status(D1), DocStatus::Synced);
    }

    #[test]
    fn newest_blob_wins_in_both_directions() {
        let mut a = SyncEngine::new(MemReplica::default(), Scope::All);
        let mut b = SyncEngine::new(MemReplica::default(), Scope::All);
        a.replica_mut().put_blob(BlobKind::Item, 1, 10, "a-old");
        b.replica_mut().put_blob(BlobKind::Item, 1, 20, "b-new");
        a.replica_mut().put_blob(BlobKind::Link, 2, 30, "a-new");
        b.replica_mut().put_blob(BlobKind::Link, 2, 5, "b-old");
        b.replica_mut()
            .put_blob(BlobKind::Workspace, 3, 1, "only-b");

        round(&mut a, &mut b);

        for engine in [&a, &b] {
            let r = engine.replica();
            assert_eq!(r.blob_text(BlobKind::Item, 1).as_deref(), Some("b-new"));
            assert_eq!(r.blob_text(BlobKind::Link, 2).as_deref(), Some("a-new"));
            assert_eq!(
                r.blob_text(BlobKind::Workspace, 3).as_deref(),
                Some("only-b")
            );
        }
    }

    #[test]
    fn subset_scope_keeps_other_docs_and_blobs_home() {
        let scope = Scope::Subset {
            docs: HashSet::from([D1]),
            blobs: HashSet::from([BlobKey {
                kind: BlobKind::Item,
                id: [1; 16],
            }]),
        };
        let mut owner = SyncEngine::new(MemReplica::default(), scope.clone());
        let mut guest = SyncEngine::new(MemReplica::default(), scope);
        owner.replica_mut().mark(D1, 1, 1);
        owner.replica_mut().mark(D2, 1, 1);
        owner.replica_mut().put_blob(BlobKind::Item, 1, 1, "shared");
        owner
            .replica_mut()
            .put_blob(BlobKind::Item, 2, 1, "private");
        guest.replica_mut().mark(D2, 2, 7);

        round(&mut owner, &mut guest);

        assert_eq!(marks(&guest, D1), vec![(1, 1)]);
        assert!(!guest.replica().docs.contains_key(&D2) || marks(&guest, D2) == vec![(2, 7)]);
        assert_eq!(marks(&owner, D2), vec![(1, 1)]);
        assert_eq!(
            guest.replica().blob_text(BlobKind::Item, 1).as_deref(),
            Some("shared")
        );
        assert_eq!(guest.replica().blob_text(BlobKind::Item, 2), None);
    }

    #[test]
    fn out_of_scope_payloads_are_ignored_even_if_pushed() {
        let scope = Scope::Subset {
            docs: HashSet::from([D1]),
            blobs: HashSet::new(),
        };
        let mut guest = SyncEngine::new(MemReplica::default(), scope);
        let handled = guest
            .handle(
                A,
                Message::DocSnapshot {
                    doc: D2,
                    bytes: encode(vec![(1u64, 1u64)]),
                },
            )
            .unwrap();
        assert_eq!(handled, Handled::default());
        assert!(!guest.replica().docs.contains_key(&D2));
    }

    #[test]
    fn wire_rejects_other_protocol_versions() {
        let framed = Framed {
            version: PROTOCOL_VERSION + 1,
            message: Message::Blobs(Vec::new()),
        };
        let bytes = encode(framed);
        assert!(matches!(
            Message::from_bytes::<Infallible>(&bytes),
            Err(SyncError::Version(v)) if v == PROTOCOL_VERSION + 1
        ));
    }

    /// A library where an edit lands right after each whole document is
    /// read out, as when the user keeps writing during an exchange.
    struct EditsAfterExport(std::sync::Arc<std::sync::Mutex<MemReplica>>);

    impl Replica for EditsAfterExport {
        type Error = Infallible;

        fn docs(&self) -> Vec<(DocId, Version)> {
            self.0.docs()
        }

        fn doc_version(&self, doc: DocId) -> Option<Version> {
            self.0.doc_version(doc)
        }

        fn doc_updates_since(&self, doc: DocId, since: &Version) -> Result<Vec<u8>, Infallible> {
            self.0.doc_updates_since(doc, since)
        }

        fn doc_snapshot(&self, doc: DocId) -> Result<Vec<u8>, Infallible> {
            let bytes = self.0.doc_snapshot(doc);
            self.0.lock().unwrap().mark(doc, 1, 99);
            bytes
        }

        fn doc_import(&mut self, doc: DocId, bytes: &[u8]) -> Result<(), Infallible> {
            self.0.doc_import(doc, bytes)
        }

        fn blob_heads(&self) -> Vec<BlobHead> {
            self.0.blob_heads()
        }

        fn blobs(&self, keys: &[BlobKey]) -> Vec<Blob> {
            self.0.blobs(keys)
        }

        fn blob_merge(&mut self, blob: Blob) -> Result<bool, Infallible> {
            self.0.blob_merge(blob)
        }
    }

    #[test]
    fn an_edit_landing_while_answering_still_gets_pushed() {
        let library = std::sync::Arc::new(std::sync::Mutex::new(MemReplica::default()));
        library.lock().unwrap().mark(D1, 1, 1);
        let mut a = SyncEngine::new(EditsAfterExport(library), Scope::All);
        let mut b = SyncEngine::new(MemReplica::default(), Scope::All);
        for reply in a.handle(B, b.inventory()).unwrap().replies {
            b.handle(A, reply).unwrap();
        }
        assert_eq!(marks(&b, D1), vec![(1, 1)]);
        // The edit came after the snapshot: the next push carries it.
        let push = a.push_doc(B, D1).unwrap().expect("the late edit goes out");
        b.handle(A, push).unwrap();
        assert_eq!(marks(&b, D1), vec![(1, 1), (1, 99)]);
    }
}
