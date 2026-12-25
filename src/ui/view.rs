//! How the results are shown: which files, in what order, as a list or a grid.

use std::cmp::Ordering;

use crate::media::Category;
use crate::recovery::FoundFile;

/// Which files the results show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Filter {
    All,
    Category(Category),
    RecentlyDeleted,
}

impl Filter {
    pub fn includes(self, file: &FoundFile) -> bool {
        match self {
            Filter::All => true,
            Filter::Category(c) => file.category == c,
            Filter::RecentlyDeleted => file.recently_deleted,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Filter::All => "All Files",
            Filter::Category(category) => category.label(),
            Filter::RecentlyDeleted => "Recently Deleted",
        }
    }
}

/// How the results are shown: a list with columns, or a grid of thumbnails.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewMode {
    List,
    Grid,
}

impl ViewMode {
    pub fn to_setting(self) -> &'static str {
        match self {
            ViewMode::List => "list",
            ViewMode::Grid => "grid",
        }
    }

    pub fn from_setting(s: &str) -> Option<Self> {
        match s {
            "list" => Some(ViewMode::List),
            "grid" => Some(ViewMode::Grid),
            _ => None,
        }
    }
}

/// What the results are ordered by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortKey {
    Date,
    Name,
    Kind,
    Size,
}

impl SortKey {
    pub const ALL: [SortKey; 4] = [SortKey::Date, SortKey::Name, SortKey::Kind, SortKey::Size];

    pub fn label(self) -> &'static str {
        match self {
            SortKey::Date => "Date Modified",
            SortKey::Name => "Name",
            SortKey::Kind => "Kind",
            SortKey::Size => "Size",
        }
    }

    /// How each direction reads for this key: (ascending, descending).
    pub fn directions(self) -> (&'static str, &'static str) {
        match self {
            SortKey::Date => ("Oldest First", "Newest First"),
            SortKey::Name | SortKey::Kind => ("A to Z", "Z to A"),
            SortKey::Size => ("Smallest First", "Largest First"),
        }
    }
}

/// A sort key and its direction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sort {
    pub key: SortKey,
    pub descending: bool,
}

impl Default for Sort {
    fn default() -> Self {
        Sort::by(SortKey::Date)
    }
}

impl Sort {
    /// A key in its natural direction: newest and largest first, names A to Z.
    pub fn by(key: SortKey) -> Self {
        Sort {
            key,
            descending: matches!(key, SortKey::Date | SortKey::Size),
        }
    }

    pub fn compare(self, a: &FoundFile, b: &FoundFile) -> Ordering {
        let order = match self.key {
            // Files without a date (found by content) always go last.
            SortKey::Date => match (a.modified, b.modified) {
                (Some(x), Some(y)) => x.cmp(&y),
                (Some(_), None) => return Ordering::Less,
                (None, Some(_)) => return Ordering::Greater,
                (None, None) => Ordering::Equal,
            },
            SortKey::Name => natural_cmp(&a.filename, &b.filename),
            SortKey::Kind => a
                .kind
                .to_lowercase()
                .cmp(&b.kind.to_lowercase())
                .then_with(|| natural_cmp(&a.filename, &b.filename)),
            SortKey::Size => a.size.cmp(&b.size),
        };
        if self.descending {
            order.reverse()
        } else {
            order
        }
    }

    /// For remembering the choice between launches: "date-desc".
    pub fn to_setting(self) -> String {
        let key = match self.key {
            SortKey::Date => "date",
            SortKey::Name => "name",
            SortKey::Kind => "kind",
            SortKey::Size => "size",
        };
        format!("{key}-{}", if self.descending { "desc" } else { "asc" })
    }

    pub fn from_setting(text: &str) -> Option<Self> {
        let (key, direction) = text.split_once('-')?;
        let key = match key {
            "date" => SortKey::Date,
            "name" => SortKey::Name,
            "kind" => SortKey::Kind,
            "size" => SortKey::Size,
            _ => return None,
        };
        Some(Sort {
            key,
            descending: direction == "desc",
        })
    }
}

/// Compares names the way Finder does: numbers by value, so "IMG_2" comes
/// before "IMG_10", and letters ignoring case.
fn natural_cmp(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (a.peek().copied(), b.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let take = |it: &mut std::iter::Peekable<std::str::Chars>| {
                    let mut digits = String::new();
                    while let Some(&c) = it.peek().filter(|c| c.is_ascii_digit()) {
                        digits.push(c);
                        it.next();
                    }
                    digits
                };
                let (x, y) = (take(&mut a), take(&mut b));
                let (xt, yt) = (x.trim_start_matches('0'), y.trim_start_matches('0'));
                let order = xt
                    .len()
                    .cmp(&yt.len())
                    .then_with(|| xt.cmp(yt))
                    .then_with(|| x.len().cmp(&y.len()));
                if order != Ordering::Equal {
                    return order;
                }
            }
            (Some(x), Some(y)) => {
                let order = x.to_lowercase().cmp(y.to_lowercase());
                if order != Ordering::Equal {
                    return order;
                }
                a.next();
                b.next();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_sort_like_finder() {
        assert_eq!(natural_cmp("IMG_2.jpg", "IMG_10.jpg"), Ordering::Less);
        assert_eq!(natural_cmp("img_2.JPG", "IMG_2.jpg"), Ordering::Equal);
        assert_eq!(natural_cmp("a", "a1"), Ordering::Less);
    }

    #[test]
    fn sort_survives_a_round_trip_through_settings() {
        let sort = Sort::by(SortKey::Size);
        assert_eq!(Sort::from_setting(&sort.to_setting()), Some(sort));
    }
}
