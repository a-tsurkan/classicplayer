//! TV program guide (XMLTV, as IPTV playlists name it in `#EXTM3U url-tvg="…"`) and catch-up:
//! the provider's archive addresses for past programmes (`catchup="…"` m3u attributes).

use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use chrono::{DateTime, Local, TimeZone, Utc};
use quick_xml::events::Event;

use crate::playlist::Meta;

/// One programme, times in Unix seconds.
#[derive(Clone, Debug, PartialEq)]
pub struct Programme {
    pub start: i64,
    pub stop: i64,
    pub title: String,
    pub desc: Option<String>,
}

impl Programme {
    pub fn is_on(&self, now: i64) -> bool {
        self.start <= now && now < self.stop
    }
}

/// Programmes of the channels the playlist has.
#[derive(Default)]
pub struct Guide {
    /// XMLTV channel id (lowercase) → programmes in time order.
    programmes: HashMap<String, Vec<Programme>>,
    /// Normalized display name → channel id, for playlists without `tvg-id`.
    by_name: HashMap<String, String>,
}

/// What the playlist needs from a guide: its `tvg-id`s and normalized names.
#[derive(Default, Clone)]
pub struct Wanted {
    pub ids: HashSet<String>,
    pub names: HashSet<String>,
}

impl Wanted {
    pub fn add(&mut self, meta: &Meta) {
        if let Some(id) = &meta.tvg_id {
            let id = id.to_lowercase();
            self.ids.insert(base_id(&id).to_owned());
            self.ids.insert(id);
        }
        for name in [&meta.tvg_name, &meta.title].into_iter().flatten() {
            self.names.insert(normalize(name));
        }
    }

    pub fn is_empty(&self) -> bool {
        self.ids.is_empty() && self.names.is_empty()
    }
}

/// iptv-org style ids name a feed after "@" ("Channel.uk@HD"); other feeds of it share the guide.
fn base_id(id: &str) -> &str {
    id.split('@').next().unwrap_or(id)
}

/// "Discovery HD (1080p) [Geo-blocked]" → "discovery": matches XMLTV display names loosely.
pub fn normalize(name: &str) -> String {
    let mut out = String::new();
    let mut depth = 0;
    for c in name.chars() {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => depth = (depth - 1).max(0),
            _ if depth == 0 => out.extend(c.to_lowercase()),
            _ => {}
        }
    }
    let mut words: Vec<&str> = out.split(|c: char| !c.is_alphanumeric() && c != '+').filter(|w| !w.is_empty()).collect();
    while words.len() > 1 && matches!(*words.last().unwrap(), "hd" | "fhd" | "uhd" | "sd" | "4k" | "orig" | "hevc") {
        words.pop();
    }
    words.concat()
}

impl Guide {
    pub fn channels(&self) -> usize {
        self.programmes.len()
    }

    /// The programmes of a playlist channel, if the guide has it.
    pub fn find(&self, meta: &Meta) -> Option<&[Programme]> {
        let by_id = meta.tvg_id.as_ref().and_then(|id| {
            let id = id.to_lowercase();
            self.programmes
                .get(&id)
                .or_else(|| self.by_name.get(&format!("@{}", base_id(&id))).and_then(|id| self.programmes.get(id)))
        });
        by_id
            .or_else(|| {
                [&meta.tvg_name, &meta.title]
                    .into_iter()
                    .flatten()
                    .find_map(|name| self.by_name.get(&normalize(name)).and_then(|id| self.programmes.get(id)))
            })
            .map(Vec::as_slice)
    }

    /// The programme on air at `now`.
    pub fn now<'a>(programmes: &'a [Programme], now: i64) -> Option<&'a Programme> {
        let i = programmes.partition_point(|p| p.start <= now);
        programmes[..i].last().filter(|p| p.is_on(now))
    }

    fn merge(&mut self, other: Guide) {
        for (id, list) in other.programmes {
            let mine = self.programmes.entry(id).or_default();
            mine.extend(list);
            mine.sort_by_key(|p| p.start);
            mine.dedup_by_key(|p| p.start);
        }
        for (name, id) in other.by_name {
            self.by_name.entry(name).or_insert(id);
        }
    }

    /// Streams an XMLTV document, keeping the wanted channels' programmes from a week back
    /// to a few days ahead.
    pub fn parse(reader: impl BufRead, wanted: &Wanted, now: i64) -> Result<Guide, String> {
        let (from, to) = (now - 8 * 86_400, now + 4 * 86_400);
        // Text is trimmed per field, not per event: "&amp;" splits text into several events.
        let mut xml = quick_xml::Reader::from_reader(reader);
        let mut buf = Vec::new();
        let mut guide = Guide::default();
        let mut matched: HashSet<String> = HashSet::new();

        // Element being read.
        let mut channel: Option<(String, Vec<String>)> = None;
        let mut programme: Option<(String, Programme)> = None;
        let mut field: Option<&'static str> = None;
        let mut text = String::new();

        loop {
            let event = xml.read_event_into(&mut buf).map_err(|e| format!("XMLTV: {e}"))?;
            match event {
                Event::Start(e) => match e.local_name().as_ref() {
                    "channel" => {
                        let id = attribute(&e, "id").unwrap_or_default();
                        channel = Some((id, Vec::new()));
                    }
                    "programme" => {
                        let id = attribute(&e, "channel").unwrap_or_default().to_lowercase();
                        let start = attribute(&e, "start").and_then(|s| parse_time(&s));
                        let stop = attribute(&e, "stop").and_then(|s| parse_time(&s));
                        programme = match (start, stop) {
                            (Some(start), Some(stop)) if matched.contains(&id) && stop > from && start < to => Some((
                                id,
                                Programme { start, stop, title: String::new(), desc: None },
                            )),
                            _ => None,
                        };
                    }
                    "display-name" if channel.is_some() => {
                        field = Some("name");
                        text.clear();
                    }
                    "title" if programme.as_ref().is_some_and(|(_, p)| p.title.is_empty()) => {
                        field = Some("title");
                        text.clear();
                    }
                    "desc" if programme.as_ref().is_some_and(|(_, p)| p.desc.is_none()) => {
                        field = Some("desc");
                        text.clear();
                    }
                    _ => {}
                },
                Event::Text(t) if field.is_some() => text.push_str(&t.xml10_content()),
                Event::CData(t) if field.is_some() => text.push_str(&t.xml10_content()),
                Event::GeneralRef(r) if field.is_some() => {
                    if let Ok(Some(c)) = r.resolve_char_ref() {
                        text.push(c);
                    } else {
                        text.push_str(match r.as_ref() {
                            "amp" => "&",
                            "lt" => "<",
                            "gt" => ">",
                            "quot" => "\"",
                            "apos" => "'",
                            _ => "",
                        });
                    }
                }
                Event::End(e) => match e.local_name().as_ref() {
                    "display-name" => {
                        if let (Some("name"), Some((_, names))) = (field.take(), channel.as_mut()) {
                            names.push(text.trim().to_owned());
                        }
                    }
                    "title" => {
                        if let (Some("title"), Some((_, p))) = (field.take(), programme.as_mut()) {
                            p.title = text.trim().to_owned();
                        }
                    }
                    "desc" => {
                        if let (Some("desc"), Some((_, p))) = (field.take(), programme.as_mut()) {
                            p.desc = Some(text.trim().to_owned()).filter(|d| !d.is_empty());
                        }
                    }
                    "channel" => {
                        if let Some((id, names)) = channel.take() {
                            let key = id.to_lowercase();
                            let normalized: Vec<String> = names.iter().map(|n| normalize(n)).collect();
                            let base = base_id(&key).to_owned();
                            if wanted.ids.contains(&key)
                                || wanted.ids.contains(&base)
                                || normalized.iter().any(|n| wanted.names.contains(n))
                            {
                                for name in normalized {
                                    guide.by_name.entry(name).or_insert_with(|| key.clone());
                                }
                                guide.by_name.entry(format!("@{base}")).or_insert_with(|| key.clone());
                                matched.insert(key);
                            }
                        }
                    }
                    "programme" => {
                        if let Some((id, p)) = programme.take() {
                            guide.programmes.entry(id).or_default().push(p);
                        }
                    }
                    _ => {}
                },
                Event::Eof => break,
                _ => {}
            }
            buf.clear();
        }
        for list in guide.programmes.values_mut() {
            list.sort_by_key(|p| p.start);
            list.dedup_by_key(|p| p.start);
        }
        Ok(guide)
    }
}

fn attribute(e: &quick_xml::events::BytesStart, name: &str) -> Option<String> {
    e.try_get_attribute(name).ok().flatten().and_then(|a| a.normalized_value(quick_xml::XmlVersion::Implicit1_0).ok()).map(|v| v.into_owned())
}

/// XMLTV time: "20261207153000 +0300" (offset optional, UTC then).
pub fn parse_time(s: &str) -> Option<i64> {
    let s = s.trim();
    let digits: String = s.chars().take_while(char::is_ascii_digit).collect();
    if digits.len() < 12 {
        return None;
    }
    let field = |range: std::ops::Range<usize>| digits.get(range).and_then(|d| d.parse::<u32>().ok());
    let (year, month, day) = (field(0..4)? as i32, field(4..6)?, field(6..8)?);
    let (hour, minute, second) = (field(8..10)?, field(10..12)?, field(12..14).unwrap_or(0));
    let local = chrono::NaiveDate::from_ymd_opt(year, month, day)?.and_hms_opt(hour, minute, second)?;
    let rest = s[digits.len()..].trim();
    let offset = match rest.as_bytes() {
        [sign @ (b'+' | b'-'), ..] if rest.len() >= 5 => {
            let hours: i64 = rest[1..3].parse().ok()?;
            let minutes: i64 = rest[3..5].parse().ok()?;
            let value = hours * 3600 + minutes * 60;
            if *sign == b'-' { -value } else { value }
        }
        _ => 0,
    };
    Some(local.and_utc().timestamp() - offset)
}

// ------------------------------------------------------------------ download

fn cache_path(url: &str) -> Option<PathBuf> {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    url.hash(&mut hasher);
    Some(dirs::cache_dir()?.join("ClassicPlayer").join(format!("epg-{:016x}", hasher.finish())))
}

/// Downloads a guide (kept for 6 hours) and reads the wanted channels from it.
pub fn load(urls: &[String], wanted: &Wanted) -> Result<Guide, String> {
    let now = Utc::now().timestamp();
    let mut guide = Guide::default();
    let mut errors = Vec::new();
    for url in urls {
        match load_one(url, wanted, now) {
            Ok(one) => guide.merge(one),
            Err(e) => errors.push(e),
        }
    }
    if guide.programmes.is_empty() {
        return Err(errors.into_iter().next().unwrap_or_else(|| "no programmes for these channels".into()));
    }
    Ok(guide)
}

fn load_one(url: &str, wanted: &Wanted, now: i64) -> Result<Guide, String> {
    let file = if url.contains("://") {
        let path = cache_path(url).ok_or("no cache folder")?;
        let fresh = std::fs::metadata(&path)
            .and_then(|m| m.modified())
            .is_ok_and(|t| SystemTime::now().duration_since(t).unwrap_or_default() < Duration::from_secs(6 * 3600));
        if !fresh {
            download(url, &path)?;
        }
        path
    } else {
        PathBuf::from(url)
    };
    let mut reader = BufReader::with_capacity(1 << 16, std::fs::File::open(&file).map_err(|e| e.to_string())?);
    let gzip = reader.fill_buf().map_err(|e| e.to_string())?.starts_with(&[0x1f, 0x8b]);
    if gzip {
        Guide::parse(BufReader::new(flate2::bufread::MultiGzDecoder::new(reader)), wanted, now)
    } else {
        Guide::parse(reader, wanted, now)
    }
}

fn download(url: &str, path: &PathBuf) -> Result<(), String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(300)))
        .user_agent(concat!("ClassicPlayer/", env!("CARGO_PKG_VERSION")))
        .build()
        .into();
    let mut response = agent.get(url).call().map_err(|e| format!("{url}: {e}"))?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let partial = path.with_extension("part");
    let mut out = std::fs::File::create(&partial).map_err(|e| e.to_string())?;
    let mut body = response.body_mut().with_config().limit(2 << 30).reader();
    std::io::copy(&mut body, &mut out).map_err(|e| format!("{url}: {e}"))?;
    drop(out);
    std::fs::rename(&partial, path).map_err(|e| e.to_string())
}

// ------------------------------------------------------------------ catch-up

/// "host:port" of an address (archive settings are kept per provider server).
pub fn host(url: &str) -> Option<String> {
    let rest = &url[url.find("://")? + 3..];
    let host = rest.split(['/', '?', '#']).next()?;
    let host = host.rsplit('@').next()?;
    (!host.is_empty()).then(|| host.to_lowercase())
}

/// The archive mode an address looks like it supports, for playlists that do not say:
/// Flussonic's `…/video.m3u8`, `index.m3u8`, `mono.m3u8`, `…/mpegts`, or Xtream Codes'
/// `/user/pass/123.ts`.
pub fn guess_catchup(source: &str) -> Option<&'static str> {
    if flussonic(source).is_some() {
        let path = source.split(['?', '#']).next().unwrap_or(source);
        let last = path.rsplit('/').next().unwrap_or("");
        if matches!(last, "video.m3u8" | "index.m3u8" | "mono.m3u8" | "mpegts") {
            return Some("flussonic");
        }
    }
    xtream(source).map(|_| "xc")
}

/// How many days back the provider keeps the channel (0: no archive).
pub fn archive_days(meta: &Meta) -> i64 {
    if meta.catchup.is_none() {
        return 0;
    }
    meta.catchup_days.map(i64::from).unwrap_or(7)
}

/// Whether `programme` can be watched from the archive now.
pub fn in_archive(meta: &Meta, programme: &Programme, now: i64) -> bool {
    let days = archive_days(meta);
    days > 0 && programme.start < now && programme.start > now - days * 86_400
}

/// The archive address of the channel `source` from `start` to `stop` (Unix seconds), after the
/// m3u's catch-up mode (the same modes as Kodi's IPTV Simple client).
pub fn archive_url(source: &str, meta: &Meta, start: i64, stop: i64, now: i64) -> Option<String> {
    let mode = meta.catchup.as_deref()?.to_ascii_lowercase();
    let template = match mode.as_str() {
        "default" => meta.catchup_source.clone().filter(|s| !s.is_empty())?,
        "append" => format!("{source}{}", meta.catchup_source.as_deref().unwrap_or("")),
        "shift" | "timeshift" => {
            let separator = if source.contains('?') { '&' } else { '?' };
            format!("{source}{separator}utc={{utc}}&lutc={{lutc}}")
        }
        "flussonic" | "flussonic-hls" | "flussonic-ts" | "fs" => flussonic(source)?,
        "xc" => xtream(source)?,
        _ => return None,
    };
    Some(fill(&template, start, stop, now))
}

/// `http://host/channel/video.m3u8?token=x` → `http://host/channel/archive-{utc}-{duration}.m3u8?token=x`
/// (Flussonic's seekable recording of all tracks; providers route these to their archive servers);
/// `…/mpegts` → `…/timeshift_abs-{utc}.ts`.
fn flussonic(source: &str) -> Option<String> {
    let (address, query) = match source.split_once('?') {
        Some((a, q)) => (a, format!("?{q}")),
        None => (source, String::new()),
    };
    let (channel, last) = address.rsplit_once('/')?;
    if !channel.contains("://") || channel.ends_with('/') {
        return None;
    }
    if last == "mpegts" {
        return Some(format!("{channel}/timeshift_abs-{{utc}}.ts{query}"));
    }
    last.strip_suffix(".m3u8")?;
    Some(format!("{channel}/archive-{{utc}}-{{duration}}.m3u8{query}"))
}

/// Xtream Codes: `http://host/user/pass/123.ts` (or `/live/user/pass/123.m3u8`) →
/// `http://host/timeshift/user/pass/<minutes>/<Y-m-d:H-M>/123.ts`.
fn xtream(source: &str) -> Option<String> {
    let scheme_end = source.find("://")? + 3;
    let host_end = scheme_end + source[scheme_end..].find('/')?;
    let host = &source[..host_end];
    let mut parts: Vec<&str> = source[host_end + 1..].split('/').collect();
    if parts.first() == Some(&"live") {
        parts.remove(0);
    }
    let [user, password, file] = parts[..] else { return None };
    let (id, extension) = file.split_once('.').unwrap_or((file, "ts"));
    if id.is_empty() || !id.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some(format!("{host}/timeshift/{user}/{password}/{{duration:60}}/{{Y}}-{{m}}-{{d}}:{{H}}-{{M}}/{id}.{extension}"))
}

/// Fills catch-up placeholders: `{utc}`/`{start}`, `{utcend}`/`{end}`, `{lutc}`/`{now}`/`{timestamp}`,
/// `{duration}`, `{offset}` (seconds; `{duration:60}` divides), `{Y}` `{m}` `{d}` `{H}` `{M}` `{S}`
/// (local start time), `{utc:Y-m-d}` style formats, and the same with a `$` in front.
pub fn fill(template: &str, start: i64, stop: i64, now: i64) -> String {
    let local = |t: i64| Local.timestamp_opt(t, 0).single();
    let utc = |t: i64| DateTime::<Utc>::from_timestamp(t, 0);
    let mut out = String::with_capacity(template.len() + 16);
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        let Some(close) = rest[open..].find('}').map(|c| open + c) else { break };
        let dollar = open > 0 && rest.as_bytes()[open - 1] == b'$';
        out.push_str(&rest[..if dollar { open - 1 } else { open }]);
        let token = &rest[open + 1..close];
        let (name, argument) = token.split_once(':').unwrap_or((token, ""));
        let divide = |v: i64| v / argument.parse::<i64>().ok().filter(|d| *d > 0).unwrap_or(1);
        let time = |t: i64, in_utc: bool| -> String {
            if argument.is_empty() {
                return t.to_string();
            }
            let format = |c: char| match c {
                'Y' => "%Y",
                'm' => "%m",
                'd' => "%d",
                'H' => "%H",
                'M' => "%M",
                'S' => "%S",
                _ => "",
            };
            let pattern: String =
                argument.chars().map(|c| if format(c).is_empty() { c.to_string() } else { format(c).into() }).collect();
            if in_utc {
                utc(t).map(|d| d.format(&pattern).to_string()).unwrap_or_default()
            } else {
                local(t).map(|d| d.format(&pattern).to_string()).unwrap_or_default()
            }
        };
        let start_part = |f: &str| local(start).map(|d| d.format(f).to_string()).unwrap_or_default();
        let value = match name {
            "utc" => Some(time(start, true)),
            "start" => Some(time(start, false)),
            "utcend" => Some(time(stop, true)),
            "end" => Some(time(stop, false)),
            "lutc" => Some(time(now, true)),
            "now" | "timestamp" => Some(time(now, false)),
            "duration" => Some(divide(stop - start).to_string()),
            "offset" => Some(divide(now - start).to_string()),
            "Y" => Some(start_part("%Y")),
            "m" => Some(start_part("%m")),
            "d" => Some(start_part("%d")),
            "H" => Some(start_part("%H")),
            "M" => Some(start_part("%M")),
            "S" => Some(start_part("%S")),
            _ => None,
        };
        match value {
            Some(v) => out.push_str(&v),
            None => out.push_str(&rest[if dollar { open - 1 } else { open }..=close]),
        }
        rest = &rest[close + 1..];
    }
    out.push_str(rest);
    out
}

/// Unix seconds now.
pub fn now() -> i64 {
    Utc::now().timestamp()
}

/// "12:30" in local time.
pub fn clock(t: i64) -> String {
    Local.timestamp_opt(t, 0).single().map(|d| d.format("%H:%M").to_string()).unwrap_or_default()
}

/// Local midnight of the day `days` from today.
pub fn day_start(days: i64) -> i64 {
    let today = Local::now().date_naive();
    let date = if days >= 0 {
        today.checked_add_days(chrono::Days::new(days as u64))
    } else {
        today.checked_sub_days(chrono::Days::new((-days) as u64))
    };
    date.and_then(|d| d.and_hms_opt(0, 0, 0))
        .and_then(|d| Local.from_local_datetime(&d).earliest())
        .map(|d| d.timestamp())
        .unwrap_or(0)
}

/// "Mon 7 Dec" for the day `days` from today.
pub fn day_label(days: i64) -> String {
    let start = day_start(days);
    let date = Local.timestamp_opt(start, 0).single().map(|d| d.format("%a %-d %b").to_string()).unwrap_or_default();
    match days {
        0 => format!("Today, {date}"),
        -1 => format!("Yesterday, {date}"),
        1 => format!("Tomorrow, {date}"),
        _ => date,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const XMLTV: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<tv>
  <channel id="News.ua"><display-name lang="uk">News One</display-name><display-name>News 1 HD</display-name></channel>
  <channel id="other"><display-name>Other</display-name></channel>
  <channel id="sport"><display-name>Sport Live</display-name></channel>
  <programme start="20261207100000 +0200" stop="20261207110000 +0200" channel="News.ua">
    <title lang="uk">Morning &amp; News</title><desc>Headlines &#8212; today</desc>
  </programme>
  <programme start="20261207110000 +0200" stop="20261207120000 +0200" channel="News.ua"><title>Noon</title></programme>
  <programme start="20261207100000 +0000" stop="20261207110000 +0000" channel="other"><title>Skipped</title></programme>
  <programme start="20261207100000" stop="20261207120000" channel="sport"><title><![CDATA[Match]]></title></programme>
</tv>"#;

    fn meta(id: Option<&str>, title: &str) -> Meta {
        Meta { tvg_id: id.map(Into::into), title: Some(title.into()), ..Meta::default() }
    }

    #[test]
    fn parses_xmltv_for_wanted_channels() {
        let news = meta(Some("news.UA"), "News");
        let sport = meta(None, "Sport Live (720p)");
        let mut wanted = Wanted::default();
        wanted.add(&news);
        wanted.add(&sport);
        let now = parse_time("20261207103000 +0200").unwrap();
        let guide = Guide::parse(XMLTV.as_bytes(), &wanted, now).unwrap();
        assert_eq!(guide.channels(), 2);
        let list = guide.find(&news).unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].title, "Morning & News");
        assert_eq!(list[0].desc.as_deref(), Some("Headlines — today"));
        assert_eq!(list[0].start, 1796630400); // 2026-12-07 08:00 UTC
        assert_eq!(Guide::now(list, now).unwrap().title, "Morning & News");
        // Matched by name, not id.
        assert_eq!(guide.find(&sport).unwrap()[0].title, "Match");
        assert!(guide.find(&meta(Some("other"), "Other")).is_none());
        // Another feed of the same channel.
        let mut wanted = Wanted::default();
        let feed = meta(Some("News.ua@HD"), "Something else");
        wanted.add(&feed);
        let guide = Guide::parse(XMLTV.as_bytes(), &wanted, now).unwrap();
        assert_eq!(guide.find(&feed).unwrap().len(), 2);
    }

    #[test]
    fn normalizes_names() {
        assert_eq!(normalize("Discovery HD (1080p) [Geo-blocked]"), "discovery");
        assert_eq!(normalize("1+1 Ukraina"), "1+1ukraina");
        assert_eq!(normalize("Euronews"), "euronews");
    }

    #[test]
    fn catchup_urls() {
        let (start, stop, now) = (1_800_000_000, 1_800_003_600, 1_800_010_000);
        let with = |mode: &str, source: Option<&str>| Meta {
            catchup: Some(mode.into()),
            catchup_source: source.map(Into::into),
            ..Meta::default()
        };
        assert_eq!(
            archive_url("http://h/ch/index.m3u8?token=x", &with("shift", None), start, stop, now).unwrap(),
            "http://h/ch/index.m3u8?token=x&utc=1800000000&lutc=1800010000"
        );
        assert_eq!(
            archive_url("http://h/ch/index.m3u8?token=x", &with("flussonic", None), start, stop, now).unwrap(),
            "http://h/ch/archive-1800000000-3600.m3u8?token=x"
        );
        assert_eq!(
            archive_url("http://h/ch/mpegts", &with("fs", None), start, stop, now).unwrap(),
            "http://h/ch/timeshift_abs-1800000000.ts"
        );
        assert_eq!(
            archive_url("http://h/live", &with("default", Some("http://h/arc/${start}-{duration:60}?o={offset}")), start, stop, now)
                .unwrap(),
            "http://h/arc/1800000000-60?o=10000"
        );
        assert_eq!(
            archive_url("http://h/live/1.m3u8", &with("append", Some("?archive={utc}&end={utcend}")), start, stop, now).unwrap(),
            "http://h/live/1.m3u8?archive=1800000000&end=1800003600"
        );
        assert_eq!(fill("{utc:Y-m-d H:M}", start, stop, now), "2027-01-15 08:00");
        let xc = archive_url("http://h:8080/live/u/p/42.ts", &with("xc", None), start, stop, now).unwrap();
        assert!(xc.starts_with("http://h:8080/timeshift/u/p/60/2027-01-1"), "{xc}");
        assert!(xc.ends_with("/42.ts"));
        assert!(archive_url("http://h/x", &Meta::default(), start, stop, now).is_none());
        assert_eq!(
            archive_url("http://s.example/20115/video.m3u8?token=t", &with("flussonic", None), start, stop, now).unwrap(),
            "http://s.example/20115/archive-1800000000-3600.m3u8?token=t"
        );
        assert_eq!(guess_catchup("http://s.example/20115/video.m3u8?token=t"), Some("flussonic"));
        assert_eq!(guess_catchup("http://h:8080/u/p/42.ts"), Some("xc"));
        assert_eq!(guess_catchup("https://cdn.example/live/master.m3u8"), None);
        assert_eq!(host("http://user@S.example:82/x?y").as_deref(), Some("s.example:82"));
    }
}
