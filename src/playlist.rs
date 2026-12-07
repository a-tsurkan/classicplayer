//! Playlist model (MPC-HC's playlist bar): order, shuffle, sorting and playlist files.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::media;

/// What an (IPTV) m3u says about an entry besides its address.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Meta {
    /// Channel / track name (`#EXTINF:…,Name`).
    pub title: Option<String>,
    /// `group-title="…"` or `#EXTGRP:`.
    pub group: Option<String>,
    /// `tvg-logo="…"` (kept so a saved playlist does not lose it).
    pub logo: Option<String>,
    /// `#EXTVLCOPT:http-user-agent=…` or `url|User-Agent=…`.
    pub user_agent: Option<String>,
    /// `#EXTVLCOPT:http-referrer=…` or `url|Referer=…`.
    pub referrer: Option<String>,
    /// `tvg-id` / `tvg-name`: the channel in the program guide.
    pub tvg_id: Option<String>,
    pub tvg_name: Option<String>,
    /// Archive: `catchup="default|append|shift|flussonic|xc"`, `catchup-source`, `catchup-days`
    /// (per channel or for the whole list in `#EXTM3U`).
    pub catchup: Option<String>,
    pub catchup_source: Option<String>,
    pub catchup_days: Option<u32>,
}

impl Meta {
    fn is_empty(&self) -> bool {
        *self == Meta::default()
    }
}

/// A playlist file read: its entries and the program guides it names (`url-tvg`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Loaded {
    pub entries: Vec<Entry>,
    pub epg: Vec<String>,
}

/// A playlist file entry.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub source: String,
    pub meta: Meta,
}

impl Entry {
    pub fn plain(source: String) -> Self {
        Entry { source, meta: Meta::default() }
    }
}

#[derive(Default)]
pub struct Playlist {
    pub items: Vec<String>,
    pub current: Option<usize>,
    pub shuffle: bool,
    /// Names, groups and HTTP headers from m3u files, by source.
    pub meta: HashMap<String, Meta>,
    /// Groups in order of first appearance (IPTV categories).
    pub groups: Vec<String>,
    /// Program guide addresses the playlist files named.
    pub epg_urls: Vec<String>,
    /// Bumped on every change of `items` or `meta`, so views can cache what they derive from them.
    pub revision: u64,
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

    /// Replaces the list (and forgets the old entries' names and groups).
    pub fn set(&mut self, items: Vec<String>) {
        self.original = items.clone();
        self.items = items;
        self.current = None;
        self.meta.clear();
        self.epg_urls.clear();
        self.reshuffle();
        self.refresh();
    }

    pub fn append(&mut self, items: Vec<String>) {
        self.original.extend(items.iter().cloned());
        self.items.extend(items);
        self.reshuffle();
        self.refresh();
    }

    pub fn clear(&mut self) {
        self.items.clear();
        self.original.clear();
        self.order.clear();
        self.meta.clear();
        self.epg_urls.clear();
        self.current = None;
        self.refresh();
    }

    /// Adds names, groups and headers read from a playlist file.
    pub fn add_meta(&mut self, meta: impl IntoIterator<Item = (String, Meta)>) {
        self.meta.extend(meta.into_iter().filter(|(_, m)| !m.is_empty()));
        self.refresh();
    }

    pub fn meta_of(&self, source: &str) -> Option<&Meta> {
        self.meta.get(source)
    }

    /// The name to show for `source`: its m3u title, else the file name (or the URL).
    pub fn title(&self, source: &str) -> String {
        match self.meta.get(source).and_then(|m| m.title.as_deref()) {
            Some(title) => title.to_owned(),
            None => media::display_name(source),
        }
    }

    pub fn group_of(&self, index: usize) -> Option<&str> {
        self.meta.get(self.items.get(index)?)?.group.as_deref()
    }

    fn refresh(&mut self) {
        self.revision += 1;
        let mut groups: Vec<String> = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for item in &self.items {
            if let Some(group) = self.meta.get(item).and_then(|m| m.group.as_ref()) {
                if seen.insert(group.as_str()) {
                    groups.push(group.clone());
                }
            }
        }
        self.groups = groups;
    }

    pub fn remove(&mut self, index: usize) {
        if index >= self.items.len() {
            return;
        }
        let removed = self.items.remove(index);
        if let Some(pos) = self.original.iter().position(|s| *s == removed) {
            self.original.remove(pos);
        }
        if !self.items.contains(&removed) {
            self.meta.remove(&removed);
        }
        self.refresh();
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
        self.revision += 1;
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
        self.revision += 1;
    }

    /// MPC's "Randomize": shuffles the list itself.
    pub fn randomize(&mut self) {
        let perm = self.permutation(self.items.len());
        let items = perm.into_iter().map(|i| self.items[i].clone()).collect();
        self.reorder(items);
    }

    pub fn sort_by_name(&mut self) {
        let mut keyed: Vec<(String, String)> = self.items.iter().map(|s| (self.title(s), s.clone())).collect();
        keyed.sort_by(|a, b| media::natural_cmp(&a.0, &b.0));
        self.reorder(keyed.into_iter().map(|(_, s)| s).collect());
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

/// Relative entries of a playlist downloaded from `url` point next to it.
fn resolve_url(url: &str, entry: &str) -> String {
    let entry = entry.trim();
    if media::is_url(entry) {
        return entry.to_owned();
    }
    let without_query = url.split(['?', '#']).next().unwrap_or(url);
    if let Some(rest) = entry.strip_prefix('/') {
        // Host-relative: scheme://host + /entry.
        let host_end = without_query.find("://").map(|i| i + 3).and_then(|i| without_query[i..].find('/').map(|j| i + j));
        return format!("{}/{rest}", &without_query[..host_end.unwrap_or(without_query.len())]);
    }
    match without_query.rfind('/') {
        Some(i) if i > without_query.find("://").map_or(0, |j| j + 2) => format!("{}{entry}", &without_query[..=i]),
        _ => format!("{without_query}/{entry}"),
    }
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

/// An HLS stream rather than a list of files or channels: mpv plays it itself.
pub fn is_hls(text: &str) -> bool {
    ["#EXT-X-TARGETDURATION", "#EXT-X-STREAM-INF", "#EXT-X-MEDIA-SEQUENCE", "#EXT-X-VERSION"]
        .iter()
        .any(|tag| text.contains(tag))
}

fn strip_prefix_ci<'a>(line: &'a str, prefix: &str) -> Option<&'a str> {
    let head = line.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix).then(|| &line[prefix.len()..])
}

fn non_empty(s: &str) -> Option<String> {
    let s = s.trim();
    (!s.is_empty()).then(|| s.to_owned())
}

/// `key="value"` pairs (keys lowercase).
fn attributes(text: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(eq) = rest.find("=\"") {
        let key = rest[..eq].rsplit(|c: char| c.is_whitespace()).next().unwrap_or("").to_ascii_lowercase();
        let after = &rest[eq + 2..];
        let Some(close) = after.find('"') else { break };
        out.push((key, after[..close].to_owned()));
        rest = &after[close + 1..];
    }
    out
}

/// Attributes shared by `#EXTINF` and (as defaults for every channel) `#EXTM3U`.
fn apply_attribute(meta: &mut Meta, key: &str, value: &str) {
    match key {
        "tvg-id" => meta.tvg_id = non_empty(value),
        "tvg-name" => meta.tvg_name = non_empty(value),
        "tvg-logo" => meta.logo = non_empty(value),
        "group-title" => meta.group = non_empty(value).or(meta.group.take()),
        "catchup" | "catchup-type" => meta.catchup = non_empty(value),
        "catchup-source" => meta.catchup_source = non_empty(value),
        "catchup-days" | "timeshift" | "tvg-rec" => {
            meta.catchup_days = value.trim().parse().ok().filter(|d| *d > 0).or(meta.catchup_days)
        }
        _ => {}
    }
}

/// `#EXTINF:-1 tvg-id="x" tvg-logo="…" group-title="News",Channel Name` into `meta`.
fn parse_extinf(rest: &str, meta: &mut Meta) {
    // The title follows the first comma outside quotes.
    let mut quoted = false;
    let split = rest.char_indices().find(|&(_, c)| {
        if c == '"' {
            quoted = !quoted;
        }
        c == ',' && !quoted
    });
    let (attributes_text, title) = match split {
        Some((i, _)) => (&rest[..i], &rest[i + 1..]),
        None => (rest, ""),
    };
    for (key, value) in attributes(attributes_text) {
        apply_attribute(meta, &key, &value);
    }
    meta.title = non_empty(title).or(meta.tvg_name.clone());
}

/// `http://host/stream|User-Agent=…&Referer=…` (Kodi's way of attaching HTTP headers).
fn split_headers(line: &str, meta: &mut Meta) -> String {
    let Some((url, headers)) = line.split_once('|').filter(|(url, _)| media::is_url(url)) else {
        return line.to_owned();
    };
    for pair in headers.split('&') {
        let Some((key, value)) = pair.split_once('=') else { continue };
        let value = non_empty(&percent_decode(value));
        match key.trim().to_ascii_lowercase().as_str() {
            "user-agent" => meta.user_agent = value,
            "referer" | "referrer" => meta.referrer = value,
            _ => {}
        }
    }
    url.to_owned()
}

/// Extended (IPTV) m3u: `#EXTINF` names and groups, `#EXTGRP`, `#EXTVLCOPT` headers, and the
/// `#EXTM3U` line's guide addresses and catch-up defaults.
fn parse_m3u(text: &str, resolve: impl Fn(&str) -> String) -> Loaded {
    let mut loaded = Loaded::default();
    let mut defaults = Meta::default();
    let mut meta = Meta::default();
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        if let Some(rest) = strip_prefix_ci(line, "#EXTM3U") {
            for (key, value) in attributes(rest) {
                match key.as_str() {
                    "url-tvg" | "x-tvg-url" | "tvg-url" => loaded.epg.extend(
                        value.split(',').filter_map(non_empty).filter(|u| !loaded.epg.contains(u)).collect::<Vec<_>>(),
                    ),
                    _ => apply_attribute(&mut defaults, &key, &value),
                }
            }
        } else if let Some(rest) = strip_prefix_ci(line, "#EXTINF:") {
            parse_extinf(rest, &mut meta);
        } else if let Some(rest) = strip_prefix_ci(line, "#EXTGRP:") {
            if meta.group.is_none() {
                meta.group = non_empty(rest);
            }
        } else if let Some(rest) = strip_prefix_ci(line, "#EXTVLCOPT:") {
            if let Some((key, value)) = rest.split_once('=') {
                match key.trim().to_ascii_lowercase().as_str() {
                    "http-user-agent" => meta.user_agent = non_empty(value),
                    "http-referrer" | "http-referer" => meta.referrer = non_empty(value),
                    _ => {}
                }
            }
        } else if !line.starts_with('#') {
            let url = split_headers(line, &mut meta);
            let mut entry_meta = std::mem::take(&mut meta);
            if entry_meta.catchup.is_none() {
                entry_meta.catchup = defaults.catchup.clone();
                entry_meta.catchup_source = entry_meta.catchup_source.or(defaults.catchup_source.clone());
            }
            entry_meta.catchup_days = entry_meta.catchup_days.or(defaults.catchup_days);
            // Archive days without a mode: the common "?utc=…&lutc=…" form.
            if entry_meta.catchup.is_none() && entry_meta.catchup_days.is_some() {
                entry_meta.catchup = Some("shift".into());
            }
            loaded.entries.push(Entry { source: resolve(&url), meta: entry_meta });
        }
    }
    loaded
}

fn parse(text: &str, ext: &str, resolve: impl Fn(&str) -> String) -> Loaded {
    let entries = match ext {
        "pls" => {
            let mut files: Vec<(u32, String)> = Vec::new();
            let mut titles: HashMap<u32, String> = HashMap::new();
            for line in text.lines() {
                let Some((key, value)) = line.split_once('=') else { continue };
                let key = key.trim().to_lowercase();
                let number = |prefix: &str| key.strip_prefix(prefix).and_then(|n| n.parse::<u32>().ok());
                if let Some(n) = number("file") {
                    files.push((n, resolve(value)));
                } else if let Some(n) = number("title") {
                    titles.extend(non_empty(value).map(|t| (n, t)));
                }
            }
            files
                .into_iter()
                .map(|(n, source)| Entry { source, meta: Meta { title: titles.remove(&n), ..Meta::default() } })
                .collect()
        }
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
                    Some((n, resolve(parts.next()?)))
                })
                .collect();
            items.sort_by_key(|(n, _)| *n);
            items.into_iter().map(|(_, p)| Entry::plain(p)).collect()
        }
        _ => return parse_m3u(text, resolve),
    };
    Loaded { entries, epg: Vec::new() }
}

fn decode(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).trim_start_matches('\u{feff}').to_owned()
}

fn extension(path: &str) -> String {
    Path::new(path.split(['?', '#']).next().unwrap_or(path))
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

/// Reads m3u/m3u8 (with IPTV extensions), pls and MPC-HC's mpcpl playlists. Relative entries are
/// resolved against the file. `Ok(None)`: the file is an HLS stream, to be played as it is.
pub fn load(path: &Path) -> Result<Option<Loaded>, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let text = decode(&bytes);
    if is_hls(&text) {
        return Ok(None);
    }
    let base = path.parent().unwrap_or(Path::new("."));
    let loaded = parse(&text, &extension(&path.to_string_lossy()), |e| resolve(base, e));
    if loaded.entries.is_empty() { Err("the playlist is empty".into()) } else { Ok(Some(loaded)) }
}

/// Downloads a playlist (an IPTV provider's m3u). `Ok(None)`: the address is an HLS stream.
pub fn fetch(url: &str) -> Result<Option<Loaded>, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_secs(60)))
        .user_agent(concat!("ClassicPlayer/", env!("CARGO_PKG_VERSION")))
        .build()
        .into();
    let mut response = agent.get(url).call().map_err(|e| e.to_string())?;
    let bytes = response.body_mut().with_config().limit(256 << 20).read_to_vec().map_err(|e| e.to_string())?;
    let text = decode(&bytes);
    if is_hls(&text) {
        return Ok(None);
    }
    let ext = match extension(url).as_str() {
        "pls" => "pls",
        _ if text.trim_start().to_ascii_lowercase().starts_with("[playlist]") => "pls",
        _ => "m3u",
    };
    let loaded = parse(&text, ext, |e| resolve_url(url, e));
    if loaded.entries.is_empty() { Err("the playlist is empty".into()) } else { Ok(Some(loaded)) }
}

fn m3u_line(meta: &Meta, item: &str) -> String {
    let mut attributes = String::new();
    let mut add = |key: &str, value: &Option<String>| {
        if let Some(value) = value {
            attributes.push_str(&format!(" {key}=\"{}\"", value.replace('"', "'")));
        }
    };
    add("tvg-id", &meta.tvg_id);
    add("tvg-name", &meta.tvg_name);
    add("tvg-logo", &meta.logo);
    add("group-title", &meta.group);
    add("catchup", &meta.catchup);
    add("catchup-source", &meta.catchup_source);
    add("catchup-days", &meta.catchup_days.map(|d| d.to_string()));
    let title = meta.title.clone().unwrap_or_else(|| media::display_name(item));
    let mut s = format!("#EXTINF:-1{attributes},{title}\n");
    if let Some(agent) = &meta.user_agent {
        s.push_str(&format!("#EXTVLCOPT:http-user-agent={agent}\n"));
    }
    if let Some(referrer) = &meta.referrer {
        s.push_str(&format!("#EXTVLCOPT:http-referrer={referrer}\n"));
    }
    s.push_str(item);
    s.push('\n');
    s
}

pub fn save(path: &Path, items: &[String], meta: &HashMap<String, Meta>, epg: &[String]) -> Result<(), String> {
    let none = Meta::default();
    let meta_of = |item: &String| meta.get(item).unwrap_or(&none);
    let title = |item: &String| meta_of(item).title.clone().unwrap_or_else(|| media::display_name(item));
    let text = match extension(&path.to_string_lossy()).as_str() {
        "pls" => {
            let mut s = String::from("[playlist]\n");
            for (i, item) in items.iter().enumerate() {
                s.push_str(&format!("File{}={}\nTitle{}={}\n", i + 1, item, i + 1, title(item)));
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
            let mut s = if epg.is_empty() {
                String::from("#EXTM3U\n")
            } else {
                format!("#EXTM3U url-tvg=\"{}\"\n", epg.join(","))
            };
            for item in items {
                s.push_str(&m3u_line(meta_of(item), item));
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
        let sources = |loaded: Loaded| loaded.entries.into_iter().map(|e| e.source).collect::<Vec<_>>();
        for ext in ["m3u8", "pls", "mpcpl"] {
            let file = dir.join(format!("list.{ext}"));
            save(&file, &items, &HashMap::new(), &[]).unwrap();
            assert_eq!(sources(load(&file).unwrap().unwrap()), items, "{ext}");
        }
        std::fs::write(dir.join("rel.m3u"), "#EXTM3U\nsub/Ep 2.mkv\nfile:///tmp/a%20b.mp4\n").unwrap();
        let loaded = sources(load(&dir.join("rel.m3u")).unwrap().unwrap());
        assert_eq!(loaded[0], dir.join("sub/Ep 2.mkv").to_string_lossy());
        assert_eq!(loaded[1], "/tmp/a b.mp4");
        // An HLS file is a stream, not a list.
        std::fs::write(dir.join("live.m3u8"), "#EXTM3U\n#EXT-X-VERSION:3\n#EXT-X-TARGETDURATION:6\nseg1.ts\n").unwrap();
        assert_eq!(load(&dir.join("live.m3u8")).unwrap(), None);
        // Names, groups and headers survive a save.
        let iptv = dir.join("tv.m3u");
        std::fs::write(&iptv, IPTV).unwrap();
        let loaded = load(&iptv).unwrap().unwrap();
        let meta: HashMap<String, Meta> = loaded.entries.iter().map(|e| (e.source.clone(), e.meta.clone())).collect();
        let copy = dir.join("copy.m3u8");
        save(&copy, &sources(loaded.clone()), &meta, &loaded.epg).unwrap();
        assert_eq!(load(&copy).unwrap().unwrap(), loaded);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    const IPTV: &str = "\u{feff}#EXTM3U url-tvg=\"http://epg.example/guide.xml,http://epg.example/2.xml.gz\" catchup=\"flussonic\" catchup-days=\"3\"
#EXTINF:-1 tvg-id=\"news.1\" tvg-name=\"News One\" tvg-logo=\"http://logo/1.png\" group-title=\"News\",News One HD
http://iptv.example/live/1.m3u8
#EXTINF:-1 tvg-name=\"Sport, Live\" group-title=\"Sport\" catchup=\"shift\" catchup-days=\"7\",
#EXTVLCOPT:http-user-agent=Mozilla/5.0
#EXTVLCOPT:http-referrer=http://site.example/
http://iptv.example/live/2.ts
#EXTINF:0,Movies 24
#EXTGRP:Movies
http://iptv.example/live/3.ts|User-Agent=VLC%2F3.0&Referer=http://ref.example/
#EXTINF:-1 group-title=\"News\",Local
/relative/4.ts
";

    #[test]
    fn iptv_m3u() {
        let loaded = parse_m3u(IPTV.trim_start_matches('\u{feff}'), |e| resolve_url("http://iptv.example/get.php?u=1", e));
        assert_eq!(loaded.epg, ["http://epg.example/guide.xml", "http://epg.example/2.xml.gz"]);
        let entries = loaded.entries;
        assert_eq!(entries.len(), 4);
        assert_eq!(entries[0].meta.tvg_id.as_deref(), Some("news.1"));
        assert_eq!(entries[0].meta.tvg_name.as_deref(), Some("News One"));
        // Catch-up from #EXTM3U unless the channel says otherwise.
        assert_eq!((entries[0].meta.catchup.as_deref(), entries[0].meta.catchup_days), (Some("flussonic"), Some(3)));
        assert_eq!((entries[1].meta.catchup.as_deref(), entries[1].meta.catchup_days), (Some("shift"), Some(7)));
        let e = &entries[0];
        assert_eq!(e.source, "http://iptv.example/live/1.m3u8");
        assert_eq!(e.meta.title.as_deref(), Some("News One HD"));
        assert_eq!(e.meta.group.as_deref(), Some("News"));
        assert_eq!(e.meta.logo.as_deref(), Some("http://logo/1.png"));
        // A comma inside quotes is not the title separator; an empty title falls back to tvg-name.
        let e = &entries[1];
        assert_eq!(e.meta.title.as_deref(), Some("Sport, Live"));
        assert_eq!(e.meta.user_agent.as_deref(), Some("Mozilla/5.0"));
        assert_eq!(e.meta.referrer.as_deref(), Some("http://site.example/"));
        let e = &entries[2];
        assert_eq!(e.source, "http://iptv.example/live/3.ts");
        assert_eq!(e.meta.group.as_deref(), Some("Movies"));
        assert_eq!(e.meta.user_agent.as_deref(), Some("VLC/3.0"));
        assert_eq!(e.meta.referrer.as_deref(), Some("http://ref.example/"));
        assert_eq!(entries[3].source, "http://iptv.example/relative/4.ts");

        let mut p = Playlist::default();
        p.set(entries.iter().map(|e| e.source.clone()).collect());
        p.add_meta(entries.into_iter().map(|e| (e.source, e.meta)));
        assert_eq!(p.groups, ["News", "Sport", "Movies"]);
        assert_eq!(p.title("http://iptv.example/live/3.ts"), "Movies 24");
        p.sort_by_name();
        assert_eq!(p.title(&p.items[0]), "Local");
    }

    #[test]
    fn relative_urls() {
        assert_eq!(resolve_url("http://h/a/list.m3u", "b/c.ts"), "http://h/a/b/c.ts");
        assert_eq!(resolve_url("http://h/a/list.m3u?x=1", "/c.ts"), "http://h/c.ts");
        assert_eq!(resolve_url("http://h", "c.ts"), "http://h/c.ts");
        assert_eq!(resolve_url("http://h/a/list.m3u", "rtmp://x/y"), "rtmp://x/y");
    }
}
