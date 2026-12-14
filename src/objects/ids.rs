use super::MapObject;
use super::map_objects::Placed;
use crate::collection::Key;
use crate::collection::sealed::RawHandle;

/// The kind of a map object.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum ObjectKind {
    /// A [`super::PointObject`].
    Point,
    /// A [`super::LineObject`].
    Line,
    /// An [`super::AreaObject`].
    Area,
    /// A [`super::TextObject`].
    Text,
}

/// A handle to an object in [`super::MapObjects`]. It stays valid when the
/// object moves to another part.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ObjectId(pub(crate) Key);

/// Resolves to the object. Use [`super::MapObjects::part_of`] for its part.
impl RawHandle for ObjectId {
    type Item = Placed;
    type Target = MapObject;
    type Mut<'a> = &'a mut MapObject;

    fn from_key(key: Key) -> Self {
        Self(key)
    }

    fn key(self) -> Key {
        self.0
    }

    fn narrow(placed: &Placed) -> Option<&MapObject> {
        Some(&placed.object)
    }

    fn narrow_mut(placed: &mut Placed) -> Option<&mut MapObject> {
        Some(&mut placed.object)
    }
}

impl MapObject {
    /// The kind of this object.
    pub fn kind(&self) -> ObjectKind {
        match self {
            Self::Point(_) => ObjectKind::Point,
            Self::Line(_) => ObjectKind::Line,
            Self::Area(_) => ObjectKind::Area,
            Self::Text(_) => ObjectKind::Text,
        }
    }
}
