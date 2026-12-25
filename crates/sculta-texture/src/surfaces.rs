//! The recipes that come with the crate, by name.

/// A built-in recipe. Its first line of text says what it looks like.
#[derive(Debug, Clone, Copy)]
pub struct Surface {
    pub name: &'static str,
    pub recipe: &'static str,
}

macro_rules! surfaces {
    ($($name:literal),*) => {
        &[$(Surface { name: $name, recipe: include_str!(concat!("../surfaces/", $name, ".tcgraph")) }),*]
    };
}

/// Every built-in recipe.
pub const SURFACES: &[Surface] =
    surfaces!["wood", "stone", "brick", "metal", "paint", "rust", "leather", "cloth", "concrete", "ground"];

impl Surface {
    pub fn find(name: &str) -> Option<&'static Self> {
        SURFACES.iter().find(|s| s.name == name)
    }

    /// One sentence on what it looks like.
    pub fn about(&self) -> &'static str {
        self.recipe.lines().next().unwrap_or_default().trim_start_matches(['#', ' '])
    }
}
