//! GitHub activity: parsing, ordering and placing it on the tree.
//!
//! The same renderer runs twice: in the generator (so the page ships with a
//! saved tree) and in the browser (to replace it with fresh data).

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::f64::consts::TAU;

#[cfg(target_arch = "wasm32")]
mod app;
mod trays;

pub use trays::{ORBITS, TRAYS, VIEW};

/// An orbit tray on the drawing: screen centre and radius.
pub struct Tray {
    pub x: f64,
    pub y: f64,
    pub r: f64,
}

pub const USER: &str = "trippusultan";
pub const PRS_URL: &str = "https://api.github.com/search/issues?q=author:trippusultan+type:pr+is:public&sort=updated&order=desc&per_page=100";
pub const COMMITS_URL: &str = "https://api.github.com/search/commits?q=author:trippusultan+is:public&sort=author-date&order=desc&per_page=40";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Pr {
    pub repo: String,
    pub number: u64,
    pub title: String,
    pub url: String,
    pub created: i64,
    pub closed: Option<i64>,
    pub merged: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Commit {
    pub repo: String,
    pub sha: String,
    pub title: String,
    pub url: String,
    pub date: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Activity {
    pub prs: Vec<Pr>,
    /// All pull requests GitHub knows of; may exceed `prs.len()`.
    pub pr_total: u64,
    pub commits: Vec<Commit>,
}

/// Seconds since the Unix epoch for `YYYY-MM-DDTHH:MM:SS[.fff](Z|±HH:MM)`.
pub fn epoch(s: &str) -> Option<i64> {
    let num = |r: std::ops::Range<usize>| s.get(r)?.parse::<i64>().ok();
    let (y, m, d) = (num(0..4)?, num(5..7)?, num(8..10)?);
    let (h, min, sec) = (num(11..13)?, num(14..16)?, num(17..19)?);
    let mut rest = s.get(19..)?;
    if let Some(frac) = rest.strip_prefix('.') {
        rest = frac.trim_start_matches(|c: char| c.is_ascii_digit());
    }
    let offset = match rest.chars().next()? {
        'Z' => 0,
        sign @ ('+' | '-') => {
            let h: i64 = rest.get(1..3)?.parse().ok()?;
            let m: i64 = rest.get(4..6)?.parse().ok()?;
            (h * 3600 + m * 60) * if sign == '-' { -1 } else { 1 }
        }
        _ => return None,
    };
    // Howard Hinnant's days_from_civil.
    let y2 = if m <= 2 { y - 1 } else { y };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let doy = (153 * ((m + 9) % 12) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(days * 86_400 + h * 3600 + min * 60 + sec - offset)
}

/// "8 Dec 2026" (UTC).
pub fn day(t: i64) -> String {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let z = t.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{d} {} {y}", MONTHS[(m - 1) as usize])
}

fn text(v: &Value, key: &str) -> Option<String> {
    v.get(key)?.as_str().map(str::to_owned)
}

fn date(v: &Value, key: &str) -> Option<i64> {
    epoch(v.get(key)?.as_str()?)
}

/// Parses a `/search/issues` response. `None` if it is not a result list
/// (for example a rate limit message).
pub fn parse_prs(json: &str) -> Option<(Vec<Pr>, u64)> {
    let root: Value = serde_json::from_str(json).ok()?;
    let items = root.get("items")?.as_array()?;
    let prs: Vec<Pr> = items
        .iter()
        .filter_map(|i| {
            let repo = text(i, "repository_url")?;
            Some(Pr {
                repo: repo.split("/repos/").nth(1)?.to_owned(),
                number: i.get("number")?.as_u64()?,
                title: text(i, "title")?,
                url: text(i, "html_url")?,
                created: date(i, "created_at")?,
                closed: date(i, "closed_at"),
                merged: i.get("pull_request").and_then(|p| date(p, "merged_at")),
            })
        })
        .collect();
    let total = root.get("total_count")?.as_u64()?;
    Some((prs, total))
}

/// Parses a `/search/commits` response, keeping public repositories only and
/// dropping author names and addresses.
pub fn parse_commits(json: &str) -> Option<Vec<Commit>> {
    let root: Value = serde_json::from_str(json).ok()?;
    let items = root.get("items")?.as_array()?;
    Some(
        items
            .iter()
            .filter_map(|i| {
                let repo = i.get("repository")?;
                if repo.get("private")?.as_bool()? {
                    return None;
                }
                let commit = i.get("commit")?;
                let message = commit.get("message")?.as_str()?;
                Some(Commit {
                    repo: text(repo, "full_name")?,
                    sha: text(i, "sha")?,
                    title: message.lines().next().unwrap_or("").to_owned(),
                    url: text(i, "html_url")?,
                    date: date(commit.get("author")?, "date")?,
                })
            })
            .collect(),
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Merged,
    Open,
    Closed,
    Commit,
}

/// One contribution: a pull request or a commit.
#[derive(Debug, Clone)]
pub struct Node {
    /// Latest activity: merged, closed, opened or committed.
    pub at: i64,
    pub state: State,
    pub repo: String,
    pub title: String,
    pub url: String,
    pub label: String,
}

/// The pull request number a squash or merge commit says it came from.
fn landed_pr(title: &str) -> Option<u64> {
    if let Some(rest) = title.strip_prefix("Merge pull request #") {
        return rest.split_whitespace().next()?.parse().ok();
    }
    let inner = title.strip_suffix(')')?;
    inner[inner.rfind("(#")? + 2..].parse().ok()
}

/// Every contribution, newest first.
pub fn nodes(a: &Activity) -> Vec<Node> {
    let mut out = Vec::new();
    for p in &a.prs {
        let (state, at) = match (p.merged, p.closed) {
            (Some(t), _) => (State::Merged, t),
            (None, Some(t)) => (State::Closed, t),
            (None, None) => (State::Open, p.created),
        };
        out.push(Node {
            at,
            state,
            repo: p.repo.clone(),
            title: p.title.clone(),
            url: p.url.clone(),
            label: format!("#{}", p.number),
        });
    }
    let landed: HashSet<(&str, u64)> = a
        .prs
        .iter()
        .filter(|p| p.merged.is_some())
        .map(|p| (p.repo.as_str(), p.number))
        .collect();
    let mut seen = HashSet::new();
    for c in &a.commits {
        // A merged pull request already stands for the commit it landed as.
        let duplicate =
            landed_pr(&c.title).is_some_and(|n| landed.contains(&(c.repo.as_str(), n)));
        if duplicate || !seen.insert(c.sha.as_str()) {
            continue;
        }
        out.push(Node {
            at: c.date,
            state: State::Commit,
            repo: c.repo.clone(),
            title: c.title.clone(),
            url: c.url.clone(),
            label: c.sha.chars().take(7).collect(),
        });
    }
    out.sort_by(|a, b| b.at.cmp(&a.at).then(a.url.cmp(&b.url)));
    out
}

pub fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(c),
        }
    }
    out
}

/// Only links back to GitHub are allowed into the page.
pub fn safe_url(url: &str) -> &str {
    if url.starts_with("https://github.com/") {
        url
    } else {
        "https://github.com/trippusultan"
    }
}

impl State {
    pub const ALL: [State; 4] = [State::Merged, State::Open, State::Closed, State::Commit];

    pub fn name(self) -> &'static str {
        match self {
            State::Merged => "merged",
            State::Open => "open",
            State::Closed => "closed",
            State::Commit => "commit",
        }
    }

    pub fn verb(self) -> &'static str {
        match self {
            State::Merged => "Merged",
            State::Open => "Open since",
            State::Closed => "Closed",
            State::Commit => "Committed",
        }
    }
}

/// Where `n` bodies sit on a tray of this radius: the body size at which its
/// orbits hold them all, then each one's offset from the tray's centre, outer
/// orbit first. The bodies spread over the orbits in proportion to their length,
/// so a tray reads as even rings, not a crowd round its hub. Offsets are on the flat tray, y toward the viewer.
///
/// A ring seen at this tilt is half as tall as wide, so equal angles would crowd
/// its two ends. Bodies are spaced by drawn length instead.
fn orbit_spots(n: usize, radius: f64) -> (f64, Vec<(f64, f64)>) {
    // Drawn length of a ring of radius 1, from angle 0 to each step.
    const STEPS: usize = 180;
    let mut along = [0.0; STEPS + 1];
    for i in 1..=STEPS {
        let mid = TAU * (i as f64 - 0.5) / STEPS as f64;
        along[i] = along[i - 1] + mid.sin().hypot(mid.cos() / 2.0) * TAU / STEPS as f64;
    }
    let length = along[STEPS];
    let room = |size: f64| {
        ORBITS.map(|share| (length * radius * share / (2.2 * size)).floor() as usize)
    };
    let mut size = 8.5;
    // Shrinks until every body has a place, however many there are.
    while room(size).iter().sum::<usize>() < n {
        size *= 0.95;
    }
    let holds = room(size);
    let total: usize = holds.iter().sum();
    let mut each = holds.map(|h| n * h / total);
    // What the rounding left over goes to the outer orbits first.
    let mut left = n - each.iter().sum::<usize>();
    for ring in (0..ORBITS.len()).rev() {
        let more = left.min(holds[ring] - each[ring]);
        each[ring] += more;
        left -= more;
    }
    let mut spots = Vec::with_capacity(n);
    for ring in (0..ORBITS.len()).rev() {
        let (share, here) = (ORBITS[ring], each[ring]);
        for j in 0..here {
            let turn = j as f64 / here as f64 + (0.9 * ring as f64 + 0.4) / TAU;
            let at = turn.fract() * length;
            let i = along.partition_point(|&d| d < at).max(1);
            let back = (along[i] - at) / (along[i] - along[i - 1]);
            let angle = TAU * (i as f64 - back) / STEPS as f64;
            spots.push((radius * share * angle.cos(), radius * share * angle.sin()));
        }
    }
    (size, spots)
}

/// The tree with this activity on it.
pub struct Tree {
    /// SVG for the bodies, painted back to front.
    pub bodies: String,
    /// HTML naming each tray.
    pub labels: String,
    /// The newest contributions as plain text links.
    pub latest: String,
    /// Merged, open, closed and commit bodies.
    pub counts: [usize; 4],
}

/// How far a body stands above its tray, on screen.
const PIN: f64 = 9.0;

/// One body for every contribution. The six busiest repositories get a tray
/// each; the crown holds the rest.
pub fn tree(a: &Activity) -> Tree {
    let all = nodes(a);
    let mut by_repo: HashMap<&str, usize> = HashMap::new();
    for n in &all {
        *by_repo.entry(n.repo.as_str()).or_default() += 1;
    }
    let mut ranked: Vec<(&str, usize)> = by_repo.into_iter().collect();
    ranked.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    let crown = TRAYS.len() - 1;
    let tray_of: HashMap<&str, usize> = ranked
        .iter()
        .enumerate()
        .map(|(rank, (repo, _))| (*repo, rank.min(crown)))
        .collect();

    let mut counts = [0; 4];
    let mut bodies = String::new();
    let mut labels = String::new();
    for (t, tray) in TRAYS.iter().enumerate() {
        // Newest first: `orbit_spots` starts on the outermost orbit.
        let here: Vec<(usize, &Node)> = all
            .iter()
            .enumerate()
            .filter(|(_, n)| tray_of[n.repo.as_str()] == t)
            .collect();
        if here.is_empty() {
            continue;
        }
        let (size, spots) = orbit_spots(here.len(), tray.r);
        let mut placed: Vec<_> = here.iter().zip(spots).collect();
        placed.sort_by(|a, b| a.1 .1.total_cmp(&b.1 .1));
        for (&(i, n), (dx, dy)) in placed {
            counts[n.state as usize] += 1;
            // The tray is flat and seen from 30 degrees up: depth halves.
            bodies.push_str(&body(n, i, tray.x + dx, tray.y + dy / 2.0, size));
        }
        let others = ranked.len() - crown.min(ranked.len());
        let name = if t == crown {
            format!("{others} other {}", if others == 1 { "repo" } else { "repos" })
        } else {
            let repo = ranked[t].0;
            repo.split_once('/').map_or(repo, |(_, name)| name).to_owned()
        };
        // The crown is named above its bodies, the others under their trays. The
        // crown's name hangs from its lower edge, so on a small screen, where
        // names are large beside the drawing, it grows away from the bodies.
        let (edge, at) = if t == crown {
            ("bottom", VIEW.1 - (tray.y - tray.r / 2.0 - 12.0))
        } else {
            ("top", tray.y + tray.r / 2.0 + 6.0)
        };
        labels.push_str(&format!(
            "<span class=\"tray-label\" style=\"left:{:.2}%;{edge}:{:.2}%\">{} <b>{}</b></span>",
            100.0 * tray.x / VIEW.0,
            100.0 * at / VIEW.1,
            esc(&name),
            here.len()
        ));
    }

    let latest = all
        .iter()
        .take(2)
        .map(|n| {
            format!(
                "<li><a href=\"{}\" rel=\"noopener\">{}</a> <span>{} {}, {} {}</span></li>",
                esc(safe_url(&n.url)),
                esc(&n.title),
                n.state.verb(),
                day(n.at),
                esc(&n.repo),
                esc(&n.label),
            )
        })
        .collect::<String>();

    Tree {
        bodies,
        labels,
        latest: format!("<ol class=\"latest\">{latest}</ol>"),
        counts,
    }
}

/// One contribution: a lit ball once merged, a ring while open, a cube if
/// closed, a speck for a commit. `i` counts from the newest.
fn body(n: &Node, i: usize, x: f64, y: f64, size: f64) -> String {
    let top = y - PIN;
    let shape = match n.state {
        State::Merged => format!(
            "<circle class=\"ball\" cx=\"{x:.1}\" cy=\"{top:.1}\" r=\"{size:.1}\"/>\
             <circle class=\"glint\" cx=\"{:.1}\" cy=\"{:.1}\" r=\"{:.1}\"/>",
            x + size * 0.28,
            top - size * 0.28,
            size * 0.45
        ),
        State::Open => format!(
            "<circle class=\"ring\" cx=\"{x:.1}\" cy=\"{top:.1}\" r=\"{:.1}\"/>",
            size * 0.82
        ),
        State::Closed => format!(
            "<rect class=\"cube\" x=\"{:.1}\" y=\"{:.1}\" width=\"{:.1}\" height=\"{:.1}\"/>",
            x - size * 0.68,
            top - size * 0.68,
            size * 1.36,
            size * 1.36
        ),
        State::Commit => format!(
            "<circle class=\"speck\" cx=\"{x:.1}\" cy=\"{top:.1}\" r=\"{:.1}\"/>",
            size * 0.55
        ),
    };
    let when = day(n.at);
    format!(
        "<a class=\"body {state}\" href=\"{url}\" rel=\"noopener\" tabindex=\"-1\" data-i=\"{i}\" \
         data-x=\"{x:.1}\" data-y=\"{top:.1}\" data-r=\"{size:.1}\" data-verb=\"{verb}\" data-when=\"{when}\" \
         data-repo=\"{repo} {label}\" data-title=\"{title}\"><title>{verb} {when}: {title}</title>\
         <path class=\"pin\" d=\"M{x:.1} {y:.1}V{top:.1}\"/>{shape}</a>",
        state = n.state.name(),
        url = esc(safe_url(&n.url)),
        verb = n.state.verb(),
        repo = esc(&n.repo),
        label = esc(&n.label),
        title = esc(&n.title),
    )
}

/// One honest sentence about every pull request.
pub fn tally(a: &Activity) -> String {
    let merged = a.prs.iter().filter(|p| p.merged.is_some()).count();
    let open = a
        .prs
        .iter()
        .filter(|p| p.merged.is_none() && p.closed.is_none())
        .count();
    let closed = a.prs.len() - merged - open;
    let scope = if a.pr_total > a.prs.len() as u64 {
        format!("Of my latest {} pull requests", a.prs.len())
    } else {
        format!("Of my {} pull requests", a.prs.len())
    };
    let are = |n: usize| if n == 1 { "is" } else { "are" };
    format!(
        "{scope}, {merged} {} merged, {open} {} open and {closed} closed without merging.",
        are(merged),
        are(open)
    )
}

/// Merged pull requests in repositories owned by someone else, most first.
pub fn upstream(a: &Activity) -> Vec<(String, Vec<&Pr>)> {
    let mut by_repo: HashMap<&str, Vec<&Pr>> = HashMap::new();
    for p in &a.prs {
        let own = p.repo.split('/').next() == Some(USER);
        if p.merged.is_some() && !own {
            by_repo.entry(p.repo.as_str()).or_default().push(p);
        }
    }
    let mut out: Vec<(String, Vec<&Pr>)> = by_repo
        .into_iter()
        .map(|(repo, mut prs)| {
            prs.sort_by(|a, b| b.merged.cmp(&a.merged).then(b.number.cmp(&a.number)));
            (repo.to_owned(), prs)
        })
        .collect();
    out.sort_by(|a, b| b.1.len().cmp(&a.1.len()).then(a.0.cmp(&b.0)));
    out
}

/// Where one wheel scroll should glide to: the next section top in that
/// direction, or most of a screen when none is in reach (short windows, where
/// sections run taller than the screen). No move is longer than the screen.
pub fn glide_target(screens: &[f64], y: f64, view: f64, down: bool) -> f64 {
    let far = |s: f64| if down { s - y } else { y - s };
    screens
        .iter()
        .copied()
        .filter(|s| far(*s) > 2.0 && far(*s) <= view + 2.0)
        .min_by(|a, b| far(*a).total_cmp(&far(*b)))
        .unwrap_or(y + view * if down { 0.85 } else { -0.85 })
}

/// Slow out, quick through the middle, slow in. `t` runs from 0 to 1.
pub fn ease(t: f64) -> f64 {
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        1.0 - (2.0 - 2.0 * t).powi(3) / 2.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pr(repo: &str, number: u64, created: i64, closed: Option<i64>, merged: Option<i64>) -> Pr {
        Pr {
            repo: repo.into(),
            number,
            title: format!("change {number}"),
            url: format!("https://github.com/{repo}/pull/{number}"),
            created,
            closed,
            merged,
        }
    }

    fn commit(repo: &str, sha: &str, title: &str, date: i64) -> Commit {
        Commit {
            repo: repo.into(),
            sha: sha.into(),
            title: title.into(),
            url: format!("https://github.com/{repo}/commit/{sha}"),
            date,
        }
    }

    fn activity(prs: Vec<Pr>, commits: Vec<Commit>) -> Activity {
        Activity {
            pr_total: prs.len() as u64,
            prs,
            commits,
        }
    }

    #[test]
    fn dates_with_and_without_offsets() {
        assert_eq!(epoch("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(epoch("2026-12-08T10:00:00Z"), Some(1_796_724_000));
        assert_eq!(
            epoch("2026-12-08T15:30:00.000+05:30"),
            epoch("2026-12-08T10:00:00Z")
        );
        assert_eq!(
            epoch("2026-12-08T03:00:00-07:00"),
            epoch("2026-12-08T10:00:00Z")
        );
        assert_eq!(epoch("yesterday"), None);
        assert_eq!(day(1_796_724_000), "8 Dec 2026");
        assert_eq!(day(epoch("2028-02-29T23:59:59Z").unwrap()), "29 Feb 2028");
    }

    #[test]
    fn parses_search_results_and_rejects_errors() {
        let prs = r#"{"total_count":1,"items":[{"repository_url":"https://api.github.com/repos/a/b",
            "number":7,"title":"t","html_url":"https://github.com/a/b/pull/7",
            "created_at":"2026-01-01T00:00:00Z","closed_at":"2026-01-02T00:00:00Z",
            "pull_request":{"merged_at":"2026-01-02T00:00:00Z"}}]}"#;
        let (list, total) = parse_prs(prs).unwrap();
        assert_eq!(
            (list[0].repo.as_str(), list[0].number, total),
            ("a/b", 7, 1)
        );
        assert!(list[0].merged.is_some());
        assert!(parse_prs(r#"{"message":"API rate limit exceeded"}"#).is_none());
        assert!(parse_commits("<html>").is_none());
    }

    #[test]
    fn private_commits_never_get_through() {
        let json = r#"{"items":[
          {"sha":"aaa","html_url":"https://github.com/a/p/commit/aaa","repository":{"full_name":"a/p","private":true},
           "commit":{"message":"secret","author":{"date":"2026-01-01T00:00:00Z","email":"x@y.z"}}},
          {"sha":"bbb","html_url":"https://github.com/a/q/commit/bbb","repository":{"full_name":"a/q","private":false},
           "commit":{"message":"open\n\nbody","author":{"date":"2026-01-01T00:00:00Z","email":"x@y.z"}}}]}"#;
        let list = parse_commits(json).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].title, "open");
        assert!(!serde_json::to_string(&list).unwrap().contains("x@y.z"));
    }

    #[test]
    fn squash_commit_of_a_merged_pr_is_not_listed_twice() {
        let a = activity(
            vec![pr("o/r", 5, 10, Some(20), Some(20))],
            vec![
                commit("o/r", "s1", "change five (#5)", 20),
                commit("o/r", "s2", "Merge pull request #5 from me/x", 21),
                commit("o/r", "s3", "unrelated (#9)", 22),
                commit("o/r", "s3", "unrelated (#9)", 22),
            ],
        );
        let states: Vec<State> = nodes(&a).iter().map(|n| n.state).collect();
        assert_eq!(states, [State::Commit, State::Merged]);
    }

    #[test]
    fn only_real_landing_titles_name_a_pr() {
        assert_eq!(landed_pr("fix: a thing (#12)"), Some(12));
        assert_eq!(landed_pr("Merge pull request #7 from a/b"), Some(7));
        assert_eq!(landed_pr("refs #12 in passing"), None);
        assert_eq!(landed_pr("odd (#12a)"), None);
        assert_eq!(landed_pr(")"), None);
    }

    #[test]
    fn every_contribution_is_one_body_on_the_tree() {
        let a = activity(
            vec![
                pr("o/merged", 1, 10, Some(60), Some(60)),
                pr("o/closed", 2, 20, Some(50), None),
                pr("o/open", 3, 40, None, None),
            ],
            vec![commit("o/open", "s1", "work", 45)],
        );
        let order: Vec<State> = nodes(&a).iter().map(|n| n.state).collect();
        assert_eq!(
            order,
            [State::Merged, State::Closed, State::Commit, State::Open]
        );
        let t = tree(&a);
        assert_eq!(t.counts, [1, 1, 1, 1]);
        assert_eq!(t.bodies.matches("<a class=\"body").count(), 4);
        // Three repositories: three trays named, the crown left bare.
        assert_eq!(t.labels.matches("tray-label").count(), 3);
        assert!(!t.labels.contains("other"));
        assert_eq!(
            tally(&a),
            "Of my 3 pull requests, 1 is merged, 1 is open and 1 closed without merging."
        );
    }

    #[test]
    fn a_full_load_fits_the_trays() {
        // One hundred pull requests and forty commits over thirty repositories,
        // most of them in one.
        let prs = (0..100)
            .map(|i| {
                let repo = if i < 70 { "o/huge".into() } else { format!("o/r{i}") };
                pr(&repo, i, i as i64, None, None)
            })
            .collect();
        let commits = (0..40)
            .map(|i| commit("o/huge", &format!("s{i}"), "work", 200 + i))
            .collect();
        let t = tree(&activity(prs, commits));
        assert_eq!(t.counts, [0, 100, 0, 40]);
        assert_eq!(t.bodies.matches("<a class=\"body").count(), 140);
        assert!(t.labels.contains("25 other repos"));
        for tray in &TRAYS {
            let (size, spots) = orbit_spots(110, tray.r);
            assert_eq!(spots.len(), 110);
            assert!(size > 2.0, "bodies too small to see: {size}");
            assert!(spots.iter().all(|(x, y)| x.hypot(*y) < tray.r));
        }
        // Past what any tray was meant to hold, every body still gets a place.
        assert_eq!(orbit_spots(2000, TRAYS[5].r).1.len(), 2000);
    }

    #[test]
    fn neighbours_on_an_orbit_barely_touch() {
        for tray in &TRAYS {
            let (size, spots) = orbit_spots(41, tray.r);
            for (i, a) in spots.iter().enumerate() {
                for b in &spots[i + 1..] {
                    let same_ring = (a.0.hypot(a.1) - b.0.hypot(b.1)).abs() < 0.5;
                    let apart = (a.0 - b.0).hypot((a.1 - b.1) / 2.0);
                    assert!(!same_ring || apart > 1.7 * size, "{apart} apart at size {size}");
                }
            }
        }
    }

    #[test]
    fn the_first_spots_are_the_outermost() {
        for n in [1, 9, 40, 110] {
            let (_, spots) = orbit_spots(n, TRAYS[0].r);
            let reach: Vec<f64> = spots.iter().map(|s| s.0.hypot(s.1)).collect();
            assert!(reach.windows(2).all(|w| w[0] >= w[1] - 0.01), "{n}: {reach:?}");
        }
    }

    #[test]
    fn hostile_text_is_escaped() {
        let mut p = pr("o/r", 1, 10, None, None);
        p.title = "<img src=x onerror=alert(1)>\"".into();
        p.url = "javascript:alert(1)".into();
        let t = tree(&activity(vec![p], vec![]));
        for html in [&t.bodies, &t.latest, &t.labels] {
            assert!(!html.contains("<img"));
            assert!(!html.contains("javascript:"));
        }
    }

    #[test]
    fn glides_one_section_at_a_time() {
        let screens = [0.0, 900.0, 1800.0, 2700.0, 3600.0, 4500.0];
        let at = |y, down| glide_target(&screens, y, 900.0, down);
        for pair in screens.windows(2) {
            assert_eq!(at(pair[0], true), pair[1]);
            assert_eq!(at(pair[1], false), pair[0]);
        }
        // Part way down, the nearer top wins.
        assert_eq!(at(1000.0, true), 1800.0);
        assert_eq!(at(1000.0, false), 900.0);
        // A section far longer than the window is crossed in steps.
        assert_eq!(glide_target(&[0.0, 3000.0], 0.0, 900.0, true), 765.0);
        assert_eq!((ease(0.0), ease(0.5), ease(1.0)), (0.0, 0.5, 1.0));
        assert!(ease(0.25) < 0.25 && ease(0.75) > 0.75);
    }

    #[test]
    fn upstream_ignores_own_and_unmerged() {
        let a = activity(
            vec![
                pr("trippusultan/x", 1, 1, Some(2), Some(2)),
                pr("o/r", 2, 1, Some(2), None),
                pr("o/r", 3, 1, Some(3), Some(3)),
                pr("o/r", 4, 1, Some(4), Some(4)),
                pr("p/s", 5, 1, Some(2), Some(2)),
            ],
            vec![],
        );
        let u = upstream(&a);
        assert_eq!(u.len(), 2);
        assert_eq!(
            (u[0].0.as_str(), u[0].1.len(), u[0].1[0].number),
            ("o/r", 2, 4)
        );
    }
}
