use std::fmt;

/// Catalog collection of something a player can be offered, own or use outside of a fight.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum ProductKind {
    #[default]
    Item,
    Potion,
    Candy,
    Chest,
    Present,
    Slot,
}

impl ProductKind {
    /// Name of the collection under `data/`.
    pub const fn collection(self) -> &'static str {
        match self {
            Self::Item => "items",
            Self::Potion => "potions",
            Self::Candy => "candy",
            Self::Chest => "chest",
            Self::Present => "presents",
            Self::Slot => "slots",
        }
    }
}

/// Points to one catalog record by collection and slug.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ProductRef {
    pub kind: ProductKind,
    pub id: String,
}

impl ProductRef {
    pub fn new(kind: ProductKind, id: impl Into<String>) -> Self {
        Self {
            kind,
            id: id.into(),
        }
    }

    pub fn item(id: impl Into<String>) -> Self {
        Self::new(ProductKind::Item, id)
    }

    pub fn potion(id: impl Into<String>) -> Self {
        Self::new(ProductKind::Potion, id)
    }
}

impl fmt::Display for ProductRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.kind.collection(), self.id)
    }
}
