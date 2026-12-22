use crate::model::Sight;
use std::{
    fs,
    io::{self, BufReader},
    path::PathBuf,
};

#[derive(serde::Serialize, serde::Deserialize)]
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
    pub items: Vec<Card>,
    dirty: bool,
}
impl Library {
    pub fn load(path: PathBuf) -> Self {
        let mut items: Vec<Card> = fs::File::open(&path)
            .ok()
            .and_then(|file| serde_json::from_reader::<_, Vec<Card>>(BufReader::new(file)).ok())
            .unwrap_or_default()
            .into_iter()
            .map(|mut card| {
                card.sight.expand_grid();
                card
            })
            .filter(|card| card.sight.valid())
            .collect();
        let mut number = items.iter().map(|c| c.number).max().unwrap_or_default();
        for card in items.iter_mut().rev() {
            if card.number == 0 && !card.sight.is_standard() {
                number = number.saturating_add(1);
                card.number = number;
            }
        }
        Self {
            path,
            items,
            dirty: false,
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
        self.items[index].name = name.trim().chars().take(24).collect();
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
        let name = format!("Копия {}", name.chars().take(18).collect::<String>());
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
    pub fn flush(&mut self) -> io::Result<()> {
        if self.dirty {
            crate::files::atomic_json(&self.path, &self.items)?;
            self.dirty = false;
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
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
