//! Writes `index.html` from saved GitHub responses.
//!
//! Usage: `cargo run --bin site -- <data-dir> <yyyy-mm-ddThh:mm:ssZ>`

use folio::{day, epoch, esc, parse_commits, parse_prs, safe_url, tally, tree, upstream};
use folio::{Activity, State, VIEW};
use std::{env, fs, process};

/// The still part of the tree, drawn by art/tree.mjs.
const FRAME: &str = include_str!("../frame.svg");

struct Project {
    name: &'static str,
    about: &'static str,
    stack: &'static str,
    image: &'static str,
    alt: &'static str,
    links: &'static [(&'static str, &'static str)],
}

const PROJECTS: [Project; 4] = [
    Project {
        name: "Kith",
        about: "Self-hosted group chat that runs as one process with one database file and no dependencies.",
        stack: "Node.js and SQLite",
        image: "assets/work/kith.webp",
        alt: "The Kith sign-in screen",
        links: &[("Open Kith", "https://kith.web.app"), ("Source", "https://github.com/trippusultan/kith")],
    },
    Project {
        name: "rytemarks",
        about: "A fast, private, self-hosted bookmark manager with full-text search and automatic backups.",
        stack: "Node.js, Express and SQLite",
        image: "assets/work/rytemarks.webp",
        alt: "The rytemarks library of saved bookmarks",
        links: &[("Case study", "portfolio/"), ("Source", "https://github.com/trippusultan/rytemarks")],
    },
    Project {
        name: "Aura",
        about: "A small image editor that works offline and keeps your pictures on your own machine.",
        stack: "TypeScript",
        image: "assets/work/aura.webp",
        alt: "Aura rotating a photograph of a lake at sunset",
        links: &[("Source", "https://github.com/trippusultan/aura")],
    },
    Project {
        name: "MemeForge",
        about: "A meme generator with templates, custom captions and share links.",
        stack: "React and Firebase",
        image: "assets/work/memeforge.webp",
        alt: "The MemeForge editor beside its template shelf",
        links: &[("Open MemeForge", "https://memegensultan.web.app"), ("Source", "https://github.com/trippusultan/meme-generator")],
    },
];

fn repo_note(repo: &str) -> &'static str {
    match repo {
        "boa-dev/boa" => "A JavaScript engine written in Rust.",
        "Muneer320/klicky" => "Keyboard sounds for Windows, macOS and Linux.",
        "oribi-oss/Oribi" => "AI-ready data context without sharing raw data.",
        "escoffier-labs/brigadestack" => "Shared memory for coding agents.",
        "PolicyEngine/policyengine-us" => "A rules engine for US taxes and benefits.",
        _ => "",
    }
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// Five repositories fit the screen. Past that, the four with the most merges get
/// a row and the rest share one line, so a new project never adds a screen.
fn upstream_html(a: &Activity) -> String {
    let all = upstream(a);
    let shown = if all.len() > 5 { 4 } else { all.len() };
    let mut html: String = all[..shown]
        .iter()
        .map(|(repo, prs)| {
            let latest: String = prs
                .iter()
                .take(3)
                .map(|p| {
                    format!(
                        "<li><a href=\"{}\" rel=\"noopener\">{}</a></li>",
                        esc(safe_url(&p.url)),
                        esc(&p.title)
                    )
                })
                .collect();
            let note = repo_note(repo);
            let note = if note.is_empty() {
                String::new()
            } else {
                format!("<p class=\"repo-note\">{note}</p>")
            };
            let (owner, name) = repo.split_once('/').unwrap_or(("", repo));
            format!(
                "<li class=\"repo\" data-reveal>\
                 <h3><a href=\"https://github.com/{full}\" rel=\"noopener\">{name}</a></h3>\
                 <p class=\"repo-owner\">by {owner}</p>\
                 <p class=\"repo-count\"><b>{count}</b> <span>{unit}</span></p>\
                 {note}<ul class=\"repo-prs\">{latest}</ul></li>",
                count = prs.len(),
                unit = if prs.len() == 1 { "merge" } else { "merges" },
                full = esc(repo),
                name = esc(name),
                owner = esc(owner),
            )
        })
        .collect();
    let rest = &all[shown..];
    if !rest.is_empty() {
        let merges: usize = rest.iter().map(|(_, prs)| prs.len()).sum();
        html.push_str(&format!(
            "<li class=\"repo-rest\"><a href=\"https://github.com/search?q=author%3Atrippusultan+is%3Apr+is%3Amerged+is%3Apublic+-user%3Atrippusultan&amp;type=pullrequests\" rel=\"noopener\"><b>{merges}</b> more merges in {} other projects</a></li>",
            rest.len()
        ));
    }
    html
}

fn projects_html() -> String {
    PROJECTS
        .iter()
        .map(|p| {
            let links: String = p
                .links
                .iter()
                .map(|(label, url)| {
                    format!(
                        "<a href=\"{url}\" rel=\"noopener\">{label}<span class=\"sr\">: {}</span></a>",
                        p.name
                    )
                })
                .collect();
            format!(
                "<li class=\"project\" data-reveal>\
                 <div class=\"shot\"><img src=\"{image}\" alt=\"{alt}\" width=\"1200\" height=\"750\" loading=\"lazy\"></div>\
                 <h3>{name}</h3><p class=\"about-it\">{about} <span class=\"stack\">{stack}.</span></p>\
                 <p class=\"project-links\">{links}</p></li>",
                image = p.image,
                alt = p.alt,
                name = p.name,
                about = p.about,
                stack = p.stack,
            )
        })
        .collect()
}

/// Buttons that are also the key to the shapes on the tree.
fn filters_html(counts: [usize; 4]) -> String {
    let mut out = format!(
        "<button type=\"button\" data-filter=\"all\" aria-pressed=\"true\" disabled>All <b>{}</b></button>",
        counts.iter().sum::<usize>()
    );
    for (state, n) in State::ALL.iter().zip(counts) {
        let label = match state {
            State::Merged => "Merged",
            State::Open => "Open",
            State::Closed => "Closed",
            State::Commit => "Commits",
        };
        out.push_str(&format!(
            "<button type=\"button\" class=\"{name}\" data-filter=\"{name}\" aria-pressed=\"false\" disabled>{label} <b>{n}</b></button>",
            name = state.name()
        ));
    }
    out
}

fn page(a: &Activity, built: i64) -> String {
    let t = tree(a);
    let repos = upstream(a);
    let merged_upstream: usize = repos.iter().map(|(_, p)| p.len()).sum();
    let saved = day(built);
    let list = projects_html();
    let year = saved.rsplit(' ').next().unwrap_or("");

    format!(
        r##"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Abdul Taufeeq, full-stack and AI engineer</title>
<meta name="description" content="Abdul Taufeeq builds web, mobile and AI software and sends fixes upstream. Live GitHub activity, merged pull requests and projects.">
<meta name="theme-color" content="#363337">
<meta property="og:title" content="Abdul Taufeeq">
<meta property="og:description" content="Full-stack and AI engineer. Live GitHub activity, merged pull requests and projects.">
<meta property="og:image" content="https://trippusultan.github.io/assets/og.jpg">
<meta property="og:url" content="https://trippusultan.github.io/">
<meta name="twitter:card" content="summary_large_image">
<link rel="icon" href="assets/icon.webp" type="image/webp">
<link rel="preconnect" href="https://fonts.googleapis.com">
<link rel="preconnect" href="https://fonts.gstatic.com" crossorigin>
<link rel="stylesheet" href="https://fonts.googleapis.com/css2?family=Bricolage+Grotesque:opsz,wght@12..96,600;12..96,800&family=Newsreader:opsz,wght@6..72,400;6..72,600&display=swap">
<link rel="preload" href="assets/portrait.webp" as="image">
<link rel="stylesheet" href="style.css">
</head>
<body>
<a class="skip" href="#activity">Skip to the work</a>
<header class="bar">
  <a class="wordmark" href="#top">trippusultan</a>
  <nav aria-label="Sections">
    <a href="#activity">Activity</a>
    <a href="#upstream">Open source</a>
    <a href="#projects">Projects</a>
    <a href="#about">About</a>
  </nav>
  <a class="button small" href="#contact">Contact</a>
</header>

<main id="top">
<section class="hero">
  <h1><span>Abdul</span> <span>Taufeeq</span></h1>
  <figure class="portrait">
    <img class="base" src="assets/portrait.webp" alt="Ink portrait of Abdul Taufeeq" width="1254" height="1254" fetchpriority="high">
    <img class="lit" src="assets/portrait.webp" alt="" width="1254" height="1254">
  </figure>
  <p class="hero-say">Full-stack and AI engineer, CTO at Ryte Productions. I build products, then fix what breaks in other people's open source.</p>
  <div class="hero-proof">
    <p><b>{merged_upstream}</b> pull requests merged into other people&#39;s projects</p>
    <p class="actions"><a class="button" href="mailto:sultantrippu@gmail.com">Email me</a> <a class="more" href="#activity">See the tree</a></p>
  </div>
</section>

<section class="activity" id="activity" data-state="saved">
  <div class="activity-head">
    <h2 data-reveal>Live from GitHub</h2>
    <p class="tally" id="tally">{tally}</p>
    <p class="how">Each tray is a repository and each body a pull request or commit, newest outermost. A commit that landed a merged pull request is not counted twice.</p>
    <div class="filters" id="filters" role="group" aria-label="Show on the tree">{filters}</div>
  </div>
  <div class="sky">
    <div class="tree" id="tree" data-show="all" tabindex="0" role="group" aria-label="Tree of contributions. Left and right arrows step through them.">
      <svg viewBox="0 0 {view_w} {view_h}">{frame}<g id="bodies">{bodies}</g><circle id="pick" r="0" aria-hidden="true"/></svg>
      <div id="labels">{labels}</div>
    </div>
  </div>
  <div class="activity-foot">
    <div id="readout">{latest}</div>
    <p class="stepper" id="stepper" hidden><button type="button" data-step="-1">Newer</button><button type="button" data-step="1">Older</button></p>
    <p class="status" id="status" role="status">Saved copy from {saved}.</p>
    <a class="more" href="https://github.com/trippusultan" rel="noopener">Full history on GitHub</a>
  </div>
</section>

<section class="upstream" id="upstream">
  <h2 data-reveal>Merged upstream</h2>
  <p class="lead" data-reveal>Code of mine that other maintainers reviewed and took in, counted on {saved}.</p>
  <ul class="repos">{upstream}</ul>
</section>

<section class="projects" id="projects">
  <h2 data-reveal>Things I built</h2>
  <ul class="project-list">{list}</ul>
  <p class="also" data-reveal>Also: <a href="https://github.com/trippusultan/denpdf" rel="noopener">denPDF</a>, a local desk for PDF work; <a href="https://github.com/trippusultan/kharchabae" rel="noopener">KharchaBae</a>, a cost-of-living map of India; and <a href="https://github.com/trippusultan/RoamReach" rel="noopener">RoamReach</a>, a meetup app for backpackers.</p>
</section>

<section class="about" id="about">
  <figure class="eyes" data-reveal>
    <img src="assets/eyes.webp" alt="Close crop of the portrait: the eyes" width="760" height="250" loading="lazy">
  </figure>
  <h2 data-reveal>What I work in</h2>
  <p class="lead" data-reveal>I take products from the database to the screen, and send what I fix back to the projects I use.</p>
  <dl>
    <div data-reveal><dt>Web</dt><dd>React, Next.js, Node.js and FastAPI, with PostgreSQL or SQLite underneath.</dd></div>
    <div data-reveal><dt>Mobile</dt><dd>React Native with Expo, Flutter, and Supabase for the realtime parts.</dd></div>
    <div data-reveal><dt>AI</dt><dd>Products built on large language models, MCP tooling and the Python services behind them.</dd></div>
    <div data-reveal><dt>Rust</dt><dd>Merged fixes in a JavaScript engine and a desktop app, and the site you are reading.</dd></div>
    <div data-reveal><dt>Shipping</dt><dd>Docker, GitHub Actions and Linux, from the commit to production.</dd></div>
  </dl>
</section>

<section class="contact" id="contact">
  <h2 data-reveal>Bring me the hard bug</h2>
  <p data-reveal>I am open to freelance, full-time and open-source work.</p>
  <p data-reveal><a class="button ink" href="mailto:sultantrippu@gmail.com">sultantrippu@gmail.com</a></p>
</section>
</main>

<footer>
  <p>Abdul Taufeeq, {year}</p>
  <p><a href="https://github.com/trippusultan" rel="noopener">GitHub</a> <a href="https://github.com/trippusultan/trippusultan.github.io" rel="noopener">Source of this page</a></p>
  <p>Built in Rust</p>
</footer>
<script type="module">
import init from "./pkg/folio.js";
init();
</script>
</body>
</html>
"##,
        tally = esc(&tally(a)),
        filters = filters_html(t.counts),
        view_w = VIEW.0,
        view_h = VIEW.1,
        frame = FRAME.trim_end(),
        bodies = t.bodies,
        labels = t.labels,
        latest = t.latest,
        upstream = upstream_html(a),
    )
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let [dir, now] = args.as_slice() else {
        eprintln!("usage: site <data-dir> <now as 2026-01-31T12:00:00Z>");
        process::exit(2);
    };
    let read = |name: &str| {
        fs::read_to_string(format!("{dir}/{name}")).unwrap_or_else(|e| {
            eprintln!("cannot read {dir}/{name}: {e}");
            process::exit(1);
        })
    };
    let (prs, pr_total) = parse_prs(&read("prs.json")).expect("prs.json is not a search result");
    let commits =
        parse_commits(&read("commits.json")).expect("commits.json is not a search result");
    let activity = Activity {
        prs,
        pr_total,
        commits,
    };
    let built = epoch(now).expect("bad date");
    fs::write("index.html", page(&activity, built)).expect("cannot write index.html");
    let merged: usize = upstream(&activity).iter().map(|(_, p)| p.len()).sum();
    println!(
        "index.html: {} pull requests, {} commits, {}",
        activity.prs.len(),
        activity.commits.len(),
        plural(merged, "upstream merge", "upstream merges")
    );
}
