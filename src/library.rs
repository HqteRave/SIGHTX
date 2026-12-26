use crate::model::Sight;
use std::{
    fs,
    io::{self, BufReader},
    path::PathBuf,
};

#[derive(serde::Serialize, serde::Deserialize, PartialEq)]
pub struct Card {
    #[serde(flatten)]
    pub sight: Sight,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub favorite: bool,
    #[serde(default)]
    number: usize,
}
fn clean_name(name: &str) -> String {
    name.replace(char::is_control, " ")
        .trim()
        .chars()
        .take(24)
        .collect()
}
impl Card {
    pub fn label(&self) -> String {
        if self.name.is_empty() && self.number > 0 {
            format!("{} {}", self.sight.title(), self.number)
        } else {
            self.title().to_owned()
        }
    }
    pub fn title(&self) -> &str {
        if self.name.is_empty() {
            self.sight.title()
        } else {
            &self.name
        }
    }
}
pub struct Library {
    path: PathBuf,
    pub recovered: bool,
    pub blocked: bool,
    pub items: Vec<Card>,
    dirty: bool,
}
impl Library {
    fn read_cards(path: &std::path::Path) -> io::Result<Vec<Card>> {
        let file = fs::File::open(path)?;
        let mut items: Vec<Card> = serde_json::from_reader(BufReader::new(file))
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        for card in &mut items {
            card.sight.expand_grid();
            if card.name.chars().any(char::is_control) {
                card.name = clean_name(&card.name);
            }
            if !card.sight.valid() || card.name.chars().count() > 24 {
                return Err(io::Error::new(io::ErrorKind::InvalidData, "invalid sight"));
            }
        }
        Ok(items)
    }
    pub fn load(path: PathBuf) -> Self {
        let backup = path.with_extension("backup.json");
        let mut recovered = false;
        let mut blocked = false;
        let mut items = match Self::read_cards(&path) {
            Ok(items) => items,
            Err(e) if e.kind() == io::ErrorKind::NotFound && !backup.exists() => Vec::new(),
            Err(e) => {
                match Self::read_cards(&backup) {
                    Ok(items) => {
                        recovered = true;
                        if e.kind() != io::ErrorKind::NotFound {
                            // Preserve the original bytes before repairing the primary.
                            let stamp = std::time::SystemTime::now()
                                .duration_since(std::time::UNIX_EPOCH)
                                .unwrap_or_default()
                                .as_nanos();
                            blocked = fs::copy(
                                &path,
                                path.with_extension(format!("corrupt-{stamp}.json")),
                            )
                            .is_err();
                        }
                        items
                    }
                    Err(_) => {
                        blocked = true;
                        Vec::new()
                    }
                }
            }
        };
        let mut number = items.iter().map(|c| c.number).max().unwrap_or_default();
        for card in items.iter_mut().rev() {
            if card.number == 0 && !card.sight.is_standard() {
                number = number.saturating_add(1);
                card.number = number;
            }
        }
        let primary_exists = path.exists();
        Self {
            path,
            dirty: recovered
                || (!blocked
                    && primary_exists
                    && Self::read_cards(&backup).as_ref().ok() != Some(&items)),
            items,
            recovered,
            blocked,
        }
    }
    pub fn remember(&mut self, s: &Sight) {
        if s.is_standard() {
            return;
        }
        if let Some(i) = self.find(s) {
            if self.items[i].sight == *s {
                return;
            }
            self.items[i].sight = s.clone();
        } else {
            self.items.insert(
                0,
                Card {
                    sight: s.clone(),
                    number: self.next_number(),
                    name: String::new(),
                    favorite: false,
                },
            );
        }
        self.dirty = true
    }
    pub fn find(&self, s: &Sight) -> Option<usize> {
        self.items.iter().position(|card| card.sight.same_design(s))
    }
    fn next_number(&self) -> usize {
        self.items
            .iter()
            .map(|c| c.number)
            .max()
            .unwrap_or_default()
            .saturating_add(1)
    }
    pub fn toggle_star(&mut self, index: usize) {
        let card = &mut self.items[index];
        card.favorite = !card.favorite;
        self.dirty = true;
    }
    pub fn star_standard(&mut self, s: Sight) {
        if let Some(i) = self.find(&s) {
            self.remove(i);
        } else {
            self.items.insert(
                0,
                Card {
                    sight: s,
                    number: 0,
                    name: String::new(),
                    favorite: true,
                },
            );
            self.dirty = true;
        }
    }
    pub fn rename(&mut self, index: usize, name: &str) {
        self.items[index].name = clean_name(name);
        self.dirty = true;
    }
    pub fn duplicate(&mut self, mut sight: Sight, name: &str) -> usize {
        let index = self.find(&sight).map_or(0, |i| i + 1);
        sight.copy_id = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos() as u64;
        while sight.copy_id == 0 || self.find(&sight).is_some() {
            sight.copy_id = sight.copy_id.wrapping_add(1);
        }
        let name = clean_name(&format!("Копия {name}"));
        self.items.insert(
            index,
            Card {
                sight,
                number: self.next_number(),
                name,
                favorite: false,
            },
        );
        self.dirty = true;
        index
    }
    pub fn reorder(&mut self, from: usize, to: usize) {
        let card = self.items.remove(from);
        self.items.insert(to, card);
        self.dirty = true;
    }
    pub fn remove(&mut self, index: usize) -> Sight {
        self.dirty = true;
        self.items.remove(index).sight
    }
    pub fn protected(&self, path: &std::path::Path) -> bool {
        let actual = fs::canonicalize(path).ok();
        [
            &self.path,
            &self.path.with_extension("backup.json"),
            &self.path.with_file_name("session.json"),
        ]
        .into_iter()
        .any(|file| {
            path == file
                || actual
                    .as_ref()
                    .is_some_and(|p| fs::canonicalize(file).as_ref().ok() == Some(p))
        })
    }
    pub fn export(&self, path: &std::path::Path) -> io::Result<()> {
        if self.blocked || self.protected(path) {
            return Err(io::Error::other("protected library"));
        }
        crate::files::atomic_json(path, &self.items)
    }
    pub fn import(&mut self, path: &std::path::Path) -> io::Result<usize> {
        if self.blocked || fs::metadata(path)?.len() > 64 * 1024 * 1024 {
            return Err(io::Error::other("unsafe import"));
        }
        let incoming = Self::read_cards(path)?;
        let before = self.items.len();
        for mut card in incoming {
            if let Some(i) = self.find(&card.sight) {
                // The same drawing can have different colors, sizing or names on
                // another PC. Keep both variants without duplicating reimports.
                let same_variant = |item: &Card| {
                    let mut original = item.sight.clone();
                    original.copy_id = card.sight.copy_id;
                    original == card.sight
                        && (item.name.is_empty() || card.name.is_empty() || item.name == card.name)
                };
                let i = if same_variant(&self.items[i]) {
                    i
                } else if let Some(other) = self.items.iter().position(same_variant) {
                    other
                } else {
                    card.sight.copy_id = self
                        .items
                        .iter()
                        .map(|c| c.sight.copy_id)
                        .max()
                        .unwrap_or(0)
                        .wrapping_add(1);
                    while card.sight.copy_id == 0 || self.find(&card.sight).is_some() {
                        card.sight.copy_id = card.sight.copy_id.wrapping_add(1);
                    }
                    self.items.push(card);
                    continue;
                };
                let current = &mut self.items[i];
                if current.name.is_empty() {
                    current.name = card.name;
                }
                current.favorite |= card.favorite;
            } else {
                self.items.push(card);
            }
        }
        self.dirty = true;
        self.flush()?;
        Ok(self.items.len() - before)
    }
    pub fn flush(&mut self) -> io::Result<()> {
        if self.blocked {
            return Err(io::Error::other("unreadable library"));
        }
        if self.dirty {
            crate::files::atomic_json(&self.path, &self.items)?;
            crate::files::atomic_json(&self.path.with_extension("backup.json"), &self.items)?;
            self.dirty = false;
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn recovery_and_transfer() {
        let dir = PathBuf::from(format!(
            "target/test-profiles/transfer-{}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("library.json");
        fs::write(&path, "[]").unwrap();
        let mut a = Library::load(path.clone());
        a.duplicate(Sight::default(), "A");
        a.toggle_star(0);
        a.rename(0, "Тест");
        a.flush().unwrap();
        let export = dir.join("export.json");
        a.export(&export).unwrap();
        fs::write(&path, "[broken").unwrap();
        let mut b = Library::load(path.clone());
        assert!(b.recovered && b.items[0].favorite);
        b.flush().unwrap();
        assert_eq!(Library::load(path.clone()).items[0].name, "Тест");
        b.remove(0);
        b.flush().unwrap();
        assert_eq!(b.import(&export).unwrap(), 1);
        assert_eq!(b.import(&export).unwrap(), 0);
        b.rename(0, "Локальная копия");
        assert_eq!(b.import(&export).unwrap(), 1);
        assert_eq!(b.import(&export).unwrap(), 0);
        assert_eq!(b.items[0].name, "Локальная копия");
        assert_eq!(b.items[1].name, "Тест");
        fs::write(&export, "[{}]").unwrap();
        assert!(b.import(&export).is_err());
        assert_eq!(b.items.len(), 2);
        fs::write(&path, "bad").unwrap();
        fs::write(path.with_extension("backup.json"), "bad").unwrap();
        let mut damaged = Library::load(path.clone());
        assert!(damaged.blocked && damaged.flush().is_err());
        assert_eq!(fs::read_to_string(path).unwrap(), "bad");
    }
    #[test]
    fn old_library_and_independent_copies() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/test-profiles");
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("old-library.json");
        let mut ring = Sight::standard(2);
        ring.size = 20;
        let mut old = serde_json::to_value(&ring).unwrap();
        old.as_object_mut().unwrap().remove("copy_id");
        fs::write(&path, serde_json::to_vec(&[old]).unwrap()).unwrap();
        let mut lib = Library::load(path.clone());
        assert_eq!(lib.items[0].sight, ring);
        lib.toggle_star(0);
        lib.rename(0, "Оригинал");
        let i = lib.duplicate(ring.clone(), "Кольцо");
        let mut copy = lib.items[i].sight.clone();
        copy.size = 9;
        lib.remember(&copy);
        assert_eq!(lib.items.len(), 2);
        assert_eq!(lib.items[0].sight, ring);
        assert!(!lib.items[i].favorite);
        lib.star_standard(Sight::standard(1));
        lib.flush().unwrap();
        let mut lib = Library::load(path);
        assert!(lib.items[0].favorite);
        assert_eq!(lib.items[1].title(), "Оригинал");
        assert_eq!(lib.items[2].sight, copy);
        lib.remove(2);
        assert!(lib.items[1].favorite);
        assert_eq!(lib.items[1].sight, ring);
    }
    #[test]
    fn library_survives_recent_eviction() {
        let folder = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/test-profiles");
        fs::create_dir_all(&folder).unwrap();
        let path = folder.join("library.json");
        fs::write(&path, "[]").unwrap();
        let mut lib = Library::load(path.clone());
        let mut c = crate::model::Config::default();
        for i in 0..9 {
            c.preset = "custom".into();
            c.pixels.fill(false);
            c.pixels[i] = true;
            c.remember();
            lib.remember(&c.sight)
        }
        assert_eq!(c.recent.len(), 6);
        lib.remember(&c.sight);
        lib.flush().unwrap();
        let lib = Library::load(path);
        assert_eq!(lib.items.len(), 9);
        assert!(lib.items[8].sight.pixels[2 * crate::model::GRID + 2]);
    }
}

#[cfg(test)]
mod release_checks {
    use super::*;
    #[test]
    fn renamed_sight_remains_readable() {
        let path = PathBuf::from(format!(
            "target/test-profiles/rename-{}.json",
            std::process::id()
        ));
        let mut lib = Library::load(path.clone());
        lib.duplicate(Sight::default(), "A");
        lib.rename(0, "Мой\tприцел");
        lib.flush().unwrap();
        let reopened = Library::load(path);
        assert!(!reopened.blocked);
        assert_eq!(reopened.items.len(), 1);
        assert_eq!(reopened.items[0].name, "Мой прицел");
        let mut legacy = reopened;
        legacy.items[0].name = "Мой\tприцел".into();
        crate::files::atomic_json(&legacy.path, &legacy.items).unwrap();
        let fixed = Library::load(legacy.path);
        assert!(!fixed.blocked && !fixed.recovered);
        assert_eq!(fixed.items[0].name, "Мой прицел");
    }
}

#[test]
fn stale_backup_after_deletion_is_repaired() {
    let dir = PathBuf::from(format!(
        "target/test-profiles/backup-repair-{}",
        std::process::id()
    ));
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("library.json");
    let mut lib = Library::load(path.clone());
    lib.duplicate(Sight::default(), "X");
    lib.flush().unwrap();
    fs::write(&path, "[]").unwrap();
    let mut reopened = Library::load(path.clone());
    reopened.flush().unwrap();
    assert!(reopened.export(&dir.join("session.json")).is_err());
    assert!(reopened.export(&dir.join("LIBRARY.JSON")).is_err());
    fs::write(&path, "bad").unwrap();
    let recovered = Library::load(path);
    assert!(recovered.recovered && recovered.items.is_empty());
}
