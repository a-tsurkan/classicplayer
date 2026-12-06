//! Playlist model (MPC-HC's playlist bar): order, shuffle, sorting and playlist files.

use std::path::{Path, PathBuf};

use crate::media;

#[derive(Default)]
pub struct Playlist {
    pub items: Vec<String>,
    pub current: Option<usize>,
    pub shuffle: bool,
    /// Play order while shuffling (indices into `items`).
    order: Vec<usize>,
    /// Order as loaded, for "Restore Original Order".
    original: Vec<String>,
    rng: u64,
}

impl Playlist {
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn current_item(&self) -> Option<&str> {
        self.current.and_then(|i| self.items.get(i)).map(String::as_str)
    }

    pub fn set(&mut self, items: Vec<String>) {
        self.original = items.clone();
        self.items = items;
        self.current = None;
        self.reshuffle();
    }

    pub fn append(&mut self, items: Vec<String>) {
        self.original.extend(items.iter().cloned());
        self.items.extend(items);
        self.reshuffle();
    }

    pub fn clear(&mut self) {
        self.items.clear();
        self.original.clear();
        self.order.clear();
        self.current = None;
    }

    pub fn remove(&mut self, index: usize) {
        if index >= self.items.len() {
            return;
        }
        let removed = self.items.remove(index);
        if let Some(pos) = self.original.iter().position(|s| *s == removed) {
            self.original.remove(pos);
        }
        self.current = match self.current {
            Some(c) if c == index => None,
            Some(c) if c > index => Some(c - 1),
            other => other,
        };
        self.reshuffle();
    }

    pub fn move_item(&mut self, index: usize, up: bool) -> Option<usize> {
        let target = if up { index.checked_sub(1)? } else { index + 1 };
        if target >= self.items.len() {
            return None;
        }
        self.items.swap(index, target);
        self.current = self.current.map(|c| if c == index { target } else if c == target { index } else { c });
        Some(target)
    }

    /// Index to play after the current one (`wrap` = repeat playlist).
    pub fn next_index(&self, wrap: bool) -> Option<usize> {
        self.step(1, wrap)
    }

    pub fn previous_index(&self, wrap: bool) -> Option<usize> {
        self.step(-1, wrap)
    }

    fn step(&self, delta: isize, wrap: bool) -> Option<usize> {
        let n = self.items.len() as isize;
        if n == 0 {
            return None;
        }
        let sequence: Vec<usize> = if self.shuffle && self.order.len() == self.items.len() {
            self.order.clone()
        } else {
            (0..self.items.len()).collect()
        };
        let pos = self.current.and_then(|c| sequence.iter().position(|&i| i == c)).map(|p| p as isize);
        let next = match pos {
            Some(p) => p + delta,
            None => if delta > 0 { 0 } else { n - 1 },
        };
        let next = if (0..n).contains(&next) {
            next
        } else if wrap {
            next.rem_euclid(n)
        } else {
            return None;
        };
        Some(sequence[next as usize])
    }

    pub fn set_shuffle(&mut self, on: bool) {
        self.shuffle = on;
        self.reshuffle();
    }

    fn random(&mut self) -> u64 {
        if self.rng == 0 {
            self.rng = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos() as u64)
                .unwrap_or(0x9E37_79B9_7F4A_7C15)
                | 1;
        }
        // xorshift64*
        self.rng ^= self.rng >> 12;
        self.rng ^= self.rng << 25;
        self.rng ^= self.rng >> 27;
        self.rng.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn permutation(&mut self, n: usize) -> Vec<usize> {
        let mut v: Vec<usize> = (0..n).collect();
        for i in (1..n).rev() {
            let j = (self.random() % (i as u64 + 1)) as usize;
            v.swap(i, j);
        }
        v
    }

    fn reshuffle(&mut self) {
        self.order = if self.shuffle { self.permutation(self.items.len()) } else { Vec::new() };
        // Keep the current item first so shuffle continues from it.
        if let (Some(c), true) = (self.current, self.shuffle) {
            if let Some(p) = self.order.iter().position(|&i| i == c) {
                self.order.swap(0, p);
            }
        }
    }

    fn reorder(&mut self, items: Vec<String>) {
        let current = self.current_item().map(str::to_owned);
        self.items = items;
        self.current = current.and_then(|c| self.items.iter().position(|s| *s == c));
        self.reshuffle();
    }

    /// MPC's "Randomize": shuffles the list itself.
    pub fn randomize(&mut self) {
        let perm = self.permutation(self.items.len());
        let items = perm.into_iter().map(|i| self.items[i].clone()).collect();
        self.reorder(items);
    }

    pub fn sort_by_name(&mut self) {
        let mut items = self.items.clone();
        items.sort_by(|a, b| media::natural_cmp(&media::display_name(a), &media::display_name(b)));
        self.reorder(items);
    }

    pub fn sort_by_path(&mut self) {
        let mut items = self.items.clone();
        items.sort_by(|a, b| media::natural_path_cmp(Path::new(a), Path::new(b)));
        self.reorder(items);
    }

    pub fn restore_order(&mut self) {
        let items = self.original.clone();
        self.reorder(items);
    }
}

// ------------------------------------------------------------------ playlist files

fn resolve(base: &Path, entry: &str) -> String {
    let entry = entry.trim();
    if media::is_url(entry) {
        if let Some(path) = entry.strip_prefix("file://") {
            return percent_decode(path);
        }
        return entry.to_owned();
    }
    let path = PathBuf::from(entry.replace('\\', std::path::MAIN_SEPARATOR_STR));
    if path.is_absolute() { path } else { base.join(path) }.to_string_lossy().into_owned()
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(v) = u8::from_str_radix(std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or(""), 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Reads m3u/m3u8, pls and MPC-HC's mpcpl playlists. Relative entries are resolved against the file.
pub fn load(path: &Path) -> Result<Vec<String>, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let text = String::from_utf8_lossy(&bytes).trim_start_matches('\u{feff}').to_owned();
    let base = path.parent().unwrap_or(Path::new("."));
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let entries: Vec<String> = match ext.as_str() {
        "pls" => text
            .lines()
            .filter_map(|l| {
                let (key, value) = l.split_once('=')?;
                key.trim().to_lowercase().starts_with("file").then(|| resolve(base, value))
            })
            .collect(),
        "mpcpl" => {
            // "<n>,filename,<path>" lines, in index order.
            let mut items: Vec<(u32, String)> = text
                .lines()
                .filter_map(|l| {
                    let mut parts = l.splitn(3, ',');
                    let n = parts.next()?.trim().parse().ok()?;
                    if parts.next()? != "filename" {
                        return None;
                    }
                    Some((n, resolve(base, parts.next()?)))
                })
                .collect();
            items.sort_by_key(|(n, _)| *n);
            items.into_iter().map(|(_, p)| p).collect()
        }
        _ => text
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .map(|l| resolve(base, l))
            .collect(),
    };
    if entries.is_empty() { Err("the playlist is empty".into()) } else { Ok(entries) }
}

pub fn save(path: &Path, items: &[String]) -> Result<(), String> {
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let text = match ext.as_str() {
        "pls" => {
            let mut s = String::from("[playlist]\n");
            for (i, item) in items.iter().enumerate() {
                s.push_str(&format!("File{}={}\nTitle{}={}\n", i + 1, item, i + 1, media::display_name(item)));
            }
            s.push_str(&format!("NumberOfEntries={}\nVersion=2\n", items.len()));
            s
        }
        "mpcpl" => {
            let mut s = String::from("MPCPLAYLIST\n");
            for (i, item) in items.iter().enumerate() {
                s.push_str(&format!("{},type,0\n{},filename,{}\n", i + 1, i + 1, item));
            }
            s
        }
        _ => {
            let mut s = String::from("#EXTM3U\n");
            for item in items {
                s.push_str(&format!("#EXTINF:-1,{}\n{}\n", media::display_name(item), item));
            }
            s
        }
    };
    std::fs::write(path, text).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(n: usize) -> Playlist {
        let mut p = Playlist::default();
        p.set((0..n).map(|i| format!("/m/{i}.mkv")).collect());
        p
    }

    #[test]
    fn next_and_previous() {
        let mut p = list(3);
        assert_eq!(p.next_index(false), Some(0));
        p.current = Some(2);
        assert_eq!(p.next_index(false), None);
        assert_eq!(p.next_index(true), Some(0));
        p.current = Some(0);
        assert_eq!(p.previous_index(true), Some(2));
    }

    #[test]
    fn shuffle_visits_everything_once() {
        let mut p = list(20);
        p.current = Some(5);
        p.set_shuffle(true);
        let mut seen = vec![5];
        while let Some(i) = p.next_index(false) {
            p.current = Some(i);
            seen.push(i);
        }
        seen.sort();
        assert_eq!(seen, (0..20).collect::<Vec<_>>());
    }

    #[test]
    fn sorting_keeps_current_and_restores() {
        let mut p = Playlist::default();
        p.set(vec!["/b/Ep 10.mkv".into(), "/a/Ep 2.mkv".into(), "/c/Ep 1.mkv".into()]);
        p.current = Some(1);
        p.sort_by_name();
        assert_eq!(p.items, ["/c/Ep 1.mkv", "/a/Ep 2.mkv", "/b/Ep 10.mkv"]);
        assert_eq!(p.current_item(), Some("/a/Ep 2.mkv"));
        p.sort_by_path();
        assert_eq!(p.items[0], "/a/Ep 2.mkv");
        p.restore_order();
        assert_eq!(p.items[0], "/b/Ep 10.mkv");
        assert_eq!(p.current, Some(1));
    }

    #[test]
    fn playlist_files_round_trip() {
        let dir = std::env::temp_dir().join(format!("classicplayer-pl-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let items = vec![dir.join("Ep 1.mkv").to_string_lossy().into_owned(), "https://example.com/live.m3u8".to_string()];
        for ext in ["m3u8", "pls", "mpcpl"] {
            let file = dir.join(format!("list.{ext}"));
            save(&file, &items).unwrap();
            assert_eq!(load(&file).unwrap(), items, "{ext}");
        }
        std::fs::write(dir.join("rel.m3u"), "#EXTM3U\nsub/Ep 2.mkv\nfile:///tmp/a%20b.mp4\n").unwrap();
        let loaded = load(&dir.join("rel.m3u")).unwrap();
        assert_eq!(loaded[0], dir.join("sub/Ep 2.mkv").to_string_lossy());
        assert_eq!(loaded[1], "/tmp/a b.mp4");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
