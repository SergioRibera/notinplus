//! What a document looks like *while* someone is working on it: ink
//! still under the pen, a pointer moving over the page.
//!
//! Sent as it happens, never stored; the committed change follows through the
//! document itself.

use std::sync::Mutex;

use notin_sync::DeviceId;

use crate::brush::{BrushPreset, HighlighterTip, InkPoint};
use crate::ids::StrokeId;
use crate::library::ItemId;

/// What one live message may take once decoded: a burst of ink, a
/// presence state.
const LIVE_CAP: usize = 1 << 20;

/// One ephemeral update of a document.
#[derive(wincode::SchemaWrite, wincode::SchemaRead, Clone, PartialEq, Debug)]
pub enum LiveMessage {
    /// Points added to a stroke since the last message. `done` closes
    /// it: the committed stroke arrives through the document.
    Ink {
        stroke: StrokeId,
        preset: BrushPreset,
        color: [u8; 4],
        opacity: f32,
        points: Vec<InkPoint>,
        done: bool,
        /// The tip of a highlight. Written after the message, where
        /// versions that do not know it never look.
        #[wincode(skip)]
        tip: Option<HighlighterTip>,
    },
    /// Where the pen hovers, in world units. `shown: false` hides it.
    Pointer { x: f32, y: f32, shown: bool },
    /// Where this person is in the document, in the format of its face.
    /// Repeated now and then, so silence means they left.
    Presence { state: Vec<u8> },
    /// They closed the document.
    Left,
}

impl LiveMessage {
    #[must_use]
    #[sismo::function("sync::live::encode")]
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut bytes = notin_plugin::encode(self).unwrap_or_default();
        if let Self::Ink { tip: Some(tip), .. } = self
            && !bytes.is_empty()
        {
            bytes.extend(notin_plugin::encode(tip).unwrap_or_default());
        }
        bytes
    }

    #[must_use]
    #[sismo::function("sync::live::decode")]
    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        let (mut message, read) = istmo::codec::decode_capped::<Self>(bytes, LIVE_CAP).ok()?;
        if let Self::Ink { tip, .. } = &mut message {
            *tip = notin_plugin::decode(bytes.get(read..)?).ok();
        }
        Some(message)
    }
}

/// A live message as a face receives it.
#[derive(Clone, PartialEq, Debug)]
pub struct LiveEvent {
    pub from: DeviceId,
    pub name: String,
    pub message: LiveMessage,
}

static LISTENERS: Mutex<Vec<(ItemId, flume::Sender<LiveEvent>)>> = Mutex::new(Vec::new());

/// Receive every live message about `item` for as long as the
/// receiver lives.
#[must_use]
pub fn watch(item: ItemId) -> flume::Receiver<LiveEvent> {
    let (tx, rx) = flume::unbounded();
    listeners().push((item, tx));
    rx
}

/// Hand `event` to every face watching `item`.
#[sismo::function("sync::live::dispatch")]
pub(super) fn dispatch(item: ItemId, event: &LiveEvent) {
    listeners().retain(|(watched, tx)| *watched != item || tx.send(event.clone()).is_ok());
}

fn listeners() -> std::sync::MutexGuard<'static, Vec<(ItemId, flume::Sender<LiveEvent>)>> {
    LISTENERS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::LiveMessage;
    use crate::brush::{BrushPreset, HighlighterTip, InkPoint};
    use crate::ids::StrokeId;

    /// Ink as versions from before highlights sent their tip know it.
    #[derive(wincode::SchemaWrite, wincode::SchemaRead, PartialEq, Debug)]
    enum Before {
        Ink {
            stroke: StrokeId,
            preset: BrushPreset,
            color: [u8; 4],
            opacity: f32,
            points: Vec<InkPoint>,
            done: bool,
        },
    }

    #[test]
    fn a_tip_travels_past_versions_that_do_not_know_it() {
        let stroke = StrokeId([4; 16]);
        let preset = BrushPreset::highlighter();
        let points = vec![InkPoint::new(1.0, 2.0, 128, 0, 0)];
        let before = Before::Ink {
            stroke,
            preset,
            color: [1, 2, 3, 4],
            opacity: 0.5,
            points: points.clone(),
            done: false,
        };
        let now = |tip| LiveMessage::Ink {
            stroke,
            preset,
            color: [1, 2, 3, 4],
            opacity: 0.5,
            points: points.clone(),
            done: false,
            tip,
        };
        let old = notin_plugin::encode(&before).expect("encode");
        assert_eq!(LiveMessage::from_bytes(&old), Some(now(None)));
        assert_eq!(now(None).to_bytes(), old, "as before without one");
        for tip in [
            HighlighterTip::Round,
            HighlighterTip::Bevel { angle_deg: 30.0 },
        ] {
            let bytes = now(Some(tip)).to_bytes();
            assert_eq!(LiveMessage::from_bytes(&bytes), Some(now(Some(tip))));
            let read: Before = notin_plugin::decode_bounded(&bytes, 1 << 20).expect("decode");
            assert_eq!(read, before);
        }
        // A tip of a later version: the ink still shows.
        let later = [old, vec![9, 9]].concat();
        assert_eq!(LiveMessage::from_bytes(&later), Some(now(None)));
    }

    #[test]
    fn a_forged_length_from_a_peer_is_dropped() {
        // Presence claiming 2^64 - 1 bytes of state.
        let forged = [2, 253, 255, 255, 255, 255, 255, 255, 255, 255];
        assert!(LiveMessage::from_bytes(&forged).is_none());
    }
}
