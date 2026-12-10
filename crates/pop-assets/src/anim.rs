//! Sprite animations: `VSTART-0.ANI`, `VFRA-0.ANI` and `VELE-0.ANI`.
//!
//! Three linked tables:
//!
//! * `VSTART` (4 bytes each): an animation in one of eight view directions
//!   points at its first frame.
//! * `VFRA` (8 bytes): a frame; points at its first element and at the next
//!   frame. Frames form a ring.
//! * `VELE` (10 bytes): an element; one sprite drawn at an offset, plus the
//!   next element. A frame is composed of several elements (body, head,
//!   tribe-coloured parts, held items...).

use crate::reader::Reader;
use crate::{GameDir, Result};

#[derive(Debug, Clone, Copy)]
pub struct Element {
    /// Index into `HSPR0-0.DAT`.
    pub sprite: usize,
    pub x: i16,
    pub y: i16,
    /// Mirror horizontally.
    pub flip_x: bool,
    pub flip_y: bool,
    pub hidden: bool,
    /// Raw flag word, kept until every bit is understood.
    pub flags: u16,
    /// Tribe this element belongs to, for tribe-coloured parts.
    pub tribe: u8,
    /// `1` marks a tribe specific element, larger values a unit-type one.
    pub variant: u8,
}

impl Element {
    pub fn is_tribe_specific(&self) -> bool {
        self.variant == 1 && (self.flags & 0x1f) == 0x10
    }

    pub fn is_type_specific(&self) -> bool {
        self.variant > 1
    }
}

#[derive(Debug, Clone)]
pub struct Frame {
    pub width: u8,
    pub height: u8,
    pub elements: Vec<Element>,
}

/// What a follower wears over the shared body animation. The five follower
/// kinds use the same frames; all but the brave add one of these elements.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Outfit {
    Warrior,
    Preacher,
    Spy,
    Firewarrior,
}

impl Outfit {
    /// The `(variant, tribe)` pair that marks this outfit's element.
    fn key(self) -> (u8, u8) {
        match self {
            Outfit::Warrior => (2, 1),
            Outfit::Preacher => (2, 2),
            Outfit::Spy => (2, 3),
            Outfit::Firewarrior => (3, 1),
        }
    }
}

impl Frame {
    /// The elements to draw, in order, for a unit of `tribe` (0..4).
    ///
    /// Every frame has common elements. Tribe 0 is drawn as is; the other
    /// tribes add an element that recolours the tribe-coloured parts.
    pub fn layers(&self, tribe: u8, outfit: Option<Outfit>) -> impl Iterator<Item = &Element> {
        let outfit = outfit.map(Outfit::key);
        self.elements.iter().filter(move |e| {
            if e.hidden {
                false
            } else if e.variant == 0 {
                true
            } else if e.variant == 1 {
                tribe != 0 && e.tribe == tribe
            } else {
                Some((e.variant, e.tribe)) == outfit
            }
        })
    }
}

#[derive(Debug, Clone)]
pub struct Animations {
    /// Frames of each `VSTART` entry.
    pub sequences: Vec<Vec<Frame>>,
    /// Every frame of `VFRA`, by its number.
    frames: Vec<Frame>,
    /// The frame after each.
    next: Vec<usize>,
}

impl Animations {
    pub fn load(game: &GameDir) -> Result<Self> {
        let vstart = game.read("data/vstart-0.ani")?;
        let vfra = game.read("data/vfra-0.ani")?;
        let vele = game.read("data/vele-0.ani")?;
        Ok(Self::parse(&vstart, &vfra, &vele))
    }

    pub fn parse(vstart: &[u8], vfra: &[u8], vele: &[u8]) -> Self {
        let frame_count = vfra.len() / 8;
        let element_count = vele.len() / 10;

        let elements_of = |mut index: usize| {
            let mut out = Vec::new();
            while index != 0 && index < element_count && out.len() < 64 {
                let mut r = Reader::at(vele, index * 10);
                let sprite_raw = r.u16();
                let x = r.i16();
                let y = r.i16();
                let flags = r.u16();
                let next = r.u16();
                out.push(Element {
                    sprite: (sprite_raw as usize / 6).saturating_sub(1),
                    x,
                    y,
                    flip_x: flags & 0x1 != 0,
                    flip_y: flags & 0x2 != 0,
                    hidden: flags & 0x1f == 0x4,
                    flags,
                    tribe: (flags >> 9) as u8,
                    variant: ((flags & 0x1f0) >> 4) as u8,
                });
                index = next as usize;
            }
            out
        };

        let mut frames = Vec::with_capacity(frame_count);
        let mut next = Vec::with_capacity(frame_count);
        for index in 0..frame_count {
            let mut r = Reader::at(vfra, index * 8);
            let element = r.u16() as usize;
            let width = r.u8();
            let height = r.u8();
            r.skip(2);
            next.push(r.u16() as usize);
            frames.push(Frame {
                width,
                height,
                elements: elements_of(element),
            });
        }
        let mut animations = Self {
            sequences: Vec::new(),
            frames,
            next,
        };
        animations.sequences = vstart
            .chunks_exact(4)
            .map(|entry| {
                let first = u16::from_le_bytes([entry[0], entry[1]]) as usize;
                animations.ring(first).into_iter().cloned().collect()
            })
            .collect();
        animations
    }

    /// The frames of `VFRA` from one on, each pointing at the next, until
    /// they come round to it again (at most 256). What the original draws
    /// for an effect is such a ring, from the frame its look names.
    pub fn ring(&self, first: usize) -> Vec<&Frame> {
        let mut frames = Vec::new();
        let mut index = first;
        while index != 0 && index < self.frames.len() && frames.len() < 256 {
            frames.push(&self.frames[index]);
            index = self.next[index];
            if index == first {
                break;
            }
        }
        frames
    }
}
