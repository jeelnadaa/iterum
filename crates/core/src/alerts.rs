//! Tells somebody's phone when backups stop. The texts name no files and no places, because they
//! pass through companies on their way.

use crate::db::Db;
use crate::storage::is_near;
use crate::win;
use iterum_format::{Code, Error, Result, crypto};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::LazyLock;
use std::time::Duration;

/// One way to somebody.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Channel {
    pub id: String,
    /// `ntfy`, `telegram`, `email`, or `ping`: an address that is called after every good backup, and
    /// belongs to a service that raises the alarm when the calls stop.
    pub kind: String,
    pub on: bool,
    /// The server. Empty for the usual one.
    pub server: String,
    pub port: u16,
    /// Who signs in to the mail server.
    pub user: String,
    /// The mail address or the chat that gets the message.
    pub to: String,
    pub added: i64,
    pub last_try: i64,
    pub last_good: i64,
    pub last_error: String,
}
/// What must not be seen: the topic of ntfy, the token of a bot, a mail password, the address to call.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Hidden {
    pub main: String,
    /// A token for an ntfy server that wants a sign-in.
    pub token: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Message {
    pub title: String,
    pub text: String,
    pub urgent: bool,
}

pub fn list(db: &Db) -> Result<Vec<Channel>> {
    Ok(db.get("alerts")?.unwrap_or_default())
}
fn put_all(db: &Db, l: &[Channel]) -> Result<()> {
    db.set("alerts", &l)
}
pub fn hidden(db: &Db, id: &str) -> Result<Hidden> {
    let s: String = db.get(&format!("alert:{id}"))?.ok_or_else(|| Error::new(Code::AuthRequired, "set this up again. Windows has no key for it any more"))?;
    let b: Vec<u8> = (0..s.len() / 2).filter_map(|i| u8::from_str_radix(s.get(i * 2..i * 2 + 2)?, 16).ok()).collect();
    Ok(serde_json::from_slice(&win::unprotect(&b)?)?)
}
/// Without a new secret the one from before stays.
pub fn save(db: &Db, mut c: Channel, h: Option<Hidden>) -> Result<Channel> {
    check(&c, h.as_ref().map(|h| h.main.as_str()))?;
    let mut l = list(db)?;
    if c.id.is_empty() {
        c.id = crypto::hex(&crypto::random::<6>());
        c.added = iterum_format::now();
    }
    if let Some(h) = h {
        db.set(&format!("alert:{}", c.id), &crypto::hex(&win::protect(&serde_json::to_vec(&h)?)?))?;
    }
    match l.iter_mut().find(|x| x.id == c.id) {
        Some(x) => *x = c.clone(),
        None => l.push(c.clone()),
    }
    put_all(db, &l)?;
    Ok(c)
}
pub fn remove(db: &Db, id: &str) -> Result<()> {
    db.unset(&format!("alert:{id}"))?;
    put_all(db, &list(db)?.into_iter().filter(|c| c.id != id).collect::<Vec<_>>())
}
/// Long enough that nobody guesses it. Whoever knows it can read what is sent there.
pub fn new_topic() -> String {
    // Somebody types it on a phone, so nothing in it looks like something else.
    const SIGNS: &[u8; 32] = b"abcdefghjkmnpqrstuvwxyz234567892";
    let l: String = crypto::random::<15>().iter().map(|b| SIGNS[*b as usize & 31] as char).collect();
    format!("iterum-{}-{}-{}", &l[..5], &l[5..10], &l[10..])
}

fn check(c: &Channel, main: Option<&str>) -> Result<()> {
    let bad = |m: &str| Err(Error::new(Code::FormatUnsupported, m));
    if main.is_some_and(|m| m.trim().is_empty()) {
        return bad("something is still empty");
    }
    match c.kind.as_str() {
        "ntfy" => {
            base(c, "https://ntfy.sh")?;
            if main.is_some_and(|t| t.len() > 64 || !t.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))) {
                return bad("a topic has only letters, digits, - and _");
            }
        }
        "telegram" => {
            base(c, "https://api.telegram.org")?;
            if main.is_some_and(|t| !t.split_once(':').is_some_and(|(a, b)| a.chars().all(|c| c.is_ascii_digit()) && b.len() > 20 && b.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_')))) {
                return bad("that is not the token of a bot. BotFather shows it as numbers, a colon and letters");
            }
            if c.to.parse::<i64>().is_err() {
                return bad("the chat is missing. Write anything to your bot, then let Iterum look for it");
            }
        }
        "email" => {
            if c.server.trim().is_empty() || c.to.parse::<lettre::Address>().is_err() || c.user.parse::<lettre::Address>().is_err() {
                return bad("the mail server or an address is not complete");
            }
        }
        "ping" => {
            if let Some(m) = main {
                url_of(m)?;
            }
        }
        _ => return bad("Iterum does not know this kind of alert"),
    }
    Ok(())
}
fn url_of(s: &str) -> Result<url::Url> {
    let u = url::Url::parse(s.trim()).map_err(|_| Error::new(Code::FormatUnsupported, "that is not a web address. It starts with https://"))?;
    if u.scheme() != "https" && !(u.scheme() == "http" && is_near(&u)) {
        return Err(Error::new(Code::PolicyBlocked, "this address has no encryption. Use one that starts with https://"));
    }
    Ok(u)
}
fn base(c: &Channel, usual: &str) -> Result<String> {
    Ok(url_of(if c.server.trim().is_empty() { usual } else { &c.server })?.as_str().trim_end_matches('/').to_string())
}

static AGENT: LazyLock<ureq::Agent> = LazyLock::new(|| ureq::Agent::config_builder().user_agent("Iterum").max_redirects(0).http_status_as_error(false).timeout_connect(Some(Duration::from_secs(10))).timeout_global(Some(Duration::from_secs(25))).build().into());

/// Errors here never repeat the address: a bot's token is part of it.
fn call(url: &str, body: Option<Value>, token: &str) -> Result<Value> {
    let gone = |_| Error::new(Code::NetworkUnavailable, "it could not be reached");
    let r = match body {
        Some(b) => {
            let mut q = AGENT.post(url).header("Content-Type", "application/json");
            if !token.is_empty() {
                q = q.header("Authorization", format!("Bearer {token}"));
            }
            q.send(b.to_string())
        }
        None => AGENT.get(url).call(),
    };
    let mut r = r.map_err(gone)?;
    let text = r.body_mut().with_config().limit(1 << 20).read_to_string().unwrap_or_default();
    match r.status().as_u16() {
        200..=299 => Ok(serde_json::from_str(&text).unwrap_or_default()),
        401 | 403 => Err(Error::new(Code::AuthRequired, "it refused the sign-in. Check the token")),
        404 => Err(Error::new(Code::NeverSeen, "it does not know this address or token")),
        429 => Err(Error::new(Code::NetworkUnavailable, "it takes no more messages for the moment")),
        // Telegram and ntfy say what is wrong, in a field of their own.
        n => {
            let v: Value = serde_json::from_str(&text).unwrap_or_default();
            let why = v["description"].as_str().or(v["error"].as_str()).unwrap_or("").chars().take(200).collect::<String>();
            Err(Error::new(if n >= 500 { Code::NetworkUnavailable } else { Code::Unknown }, if why.is_empty() { format!("it answered with {n}") } else { format!("it answered: {why}") }))
        }
    }
}

/// People who wrote to the bot lately: the number of the chat, and a name to choose by.
pub fn chats(server: &str, token: &str) -> Result<Vec<(String, String)>> {
    let c = Channel { kind: "telegram".into(), server: server.into(), to: "0".into(), ..Default::default() };
    check(&c, Some(token))?;
    let v = call(&format!("{}/bot{token}/getUpdates", base(&c, "https://api.telegram.org")?), None, "")?;
    let mut out: BTreeMap<String, String> = BTreeMap::new();
    for m in v["result"].as_array().into_iter().flatten() {
        let chat = &m["message"]["chat"];
        if let Some(id) = chat["id"].as_i64() {
            let name = ["title", "first_name", "last_name"].iter().filter_map(|k| chat[k].as_str()).collect::<Vec<_>>().join(" ");
            out.insert(id.to_string(), if name.is_empty() { "A chat".into() } else { name });
        }
    }
    Ok(out.into_iter().collect())
}

pub fn send(c: &Channel, h: &Hidden, m: &Message) -> Result<()> {
    check(c, Some(&h.main))?;
    match c.kind.as_str() {
        "ntfy" => call(&base(c, "https://ntfy.sh")?, Some(json!({ "topic": h.main, "title": m.title, "message": m.text, "priority": if m.urgent { 5 } else { 3 }, "tags": [if m.urgent { "warning" } else { "floppy_disk" }] })), &h.token).map(|_| ()),
        "telegram" => call(&format!("{}/bot{}/sendMessage", base(c, "https://api.telegram.org")?, h.main), Some(json!({ "chat_id": c.to.parse::<i64>().unwrap_or(0), "text": format!("{}\n\n{}", m.title, m.text) })), "").map(|_| ()),
        "email" => mail(c, h, m),
        _ => call(&h.main, None, "").map(|_| ()),
    }
}
fn mail(c: &Channel, h: &Hidden, m: &Message) -> Result<()> {
    use lettre::message::{Mailbox, header::ContentType};
    use lettre::transport::smtp::{SmtpTransport, authentication::Credentials};
    use lettre::{Address, Transport};
    let to = |a: &str, n: Option<&str>| a.parse::<Address>().map(|a| Mailbox::new(n.map(Into::into), a)).map_err(|_| Error::new(Code::FormatUnsupported, "that is not a mail address"));
    let letter = lettre::Message::builder().from(to(&c.user, Some("Iterum"))?).to(to(&c.to, None)?).subject(m.title.clone()).header(ContentType::TEXT_PLAIN).body(m.text.clone()).map_err(|e| Error::new(Code::Unknown, e.to_string()))?;
    let wrong = |e: lettre::transport::smtp::Error| {
        if e.is_permanent() && e.status().is_some_and(|s| matches!(u16::from(s), 530 | 534 | 535 | 538)) {
            Error::new(Code::AuthRequired, "the mail server refused the name or the password. Many services want an app password here")
        } else if let Some(s) = e.status() {
            Error::new(Code::Unknown, format!("the mail server refused the message ({s})"))
        } else {
            Error::new(Code::NetworkUnavailable, "the mail server could not be reached safely")
        }
    };
    let host = c.server.trim();
    let near = url::Url::parse(&format!("http://{host}/")).is_ok_and(|u| is_near(&u));
    // Encrypted from the start, or before anything is said. Only a server at home may do without.
    let b = if c.port == 465 { SmtpTransport::relay(host).map_err(wrong)? } else if near { SmtpTransport::builder_dangerous(host) } else { SmtpTransport::starttls_relay(host).map_err(wrong)? };
    let b = b.port(if c.port == 0 { 587 } else { c.port }).timeout(Some(Duration::from_secs(25)));
    let b = if h.main.trim().is_empty() || (near && c.port != 465) { b } else { b.credentials(Credentials::new(c.user.clone(), h.main.clone())) };
    b.build().send(&letter).map(|_| ()).map_err(wrong)
}

// ---- when ------------------------------------------------------------------------------

/// What is true right now, for deciding who hears what.
#[derive(Clone, Debug, Default)]
pub struct State {
    pub now: i64,
    /// The last backup that worked, whole or quick.
    pub last: i64,
    pub quiet_days: i64,
    pub weekly: bool,
    /// What this PC is called in the messages.
    pub pc: String,
    /// Problems that should reach somebody: the name of a warning, and its text without private names.
    pub wrong: Vec<(String, String)>,
}
const DAY: i64 = 86_400;
const AGAIN: i64 = 7 * DAY;

/// The messages that are due for one way, and what is written down once they were sent.
pub fn due(s: &State, added: i64, told: &BTreeMap<String, i64>) -> Vec<(Message, BTreeMap<String, i64>)> {
    let pc = if s.pc.trim().is_empty() { "Your PC" } else { s.pc.trim() };
    let mut out = vec![];
    let mut now_ = told.clone();
    let mut wrong = s.wrong.clone();
    let days = (s.now - s.last.max(added)) / DAY;
    if s.quiet_days > 0 && days >= s.quiet_days {
        let n = crate::items::count(days as u64, "day", "days");
        wrong.push(("quiet".into(), if s.last == 0 { format!("Nothing has been backed up yet, for {n} now.") } else { format!("Nothing has been backed up for {n}.") }));
    }
    for (id, text) in &wrong {
        if told.get(id).is_none_or(|t| s.now - t >= AGAIN) {
            now_.insert(id.clone(), s.now);
            out.push((Message { title: format!("{pc}: backup needs you"), text: format!("{text} Open Iterum on that PC to see why."), urgent: true }, now_.clone()));
        }
    }
    let over: Vec<String> = told.keys().filter(|k| *k != "weekly" && !wrong.iter().any(|w| w.0 == **k)).cloned().collect();
    if !over.is_empty() {
        over.iter().for_each(|k| { now_.remove(k); });
        if wrong.is_empty() {
            now_.insert("weekly".into(), s.now);
            out.push((Message { title: format!("{pc}: all is well again"), text: "What was wrong with the backups is over.".into(), urgent: false }, now_.clone()));
        } else {
            out.push((Message::default(), now_.clone()));
        }
    } else if s.weekly && wrong.is_empty() && s.last > 0 && s.now - told.get("weekly").copied().unwrap_or(added) >= 7 * DAY {
        now_.insert("weekly".into(), s.now);
        let age = (s.now - s.last) / DAY;
        out.push((Message { title: format!("{pc}: all is well"), text: format!("The last backup is from {}.", match age { 0 => "today".into(), 1 => "yesterday".into(), n => format!("{n} days ago") }), urgent: false }, now_));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::sync::mpsc;

    /// A server that takes one request after another and answers all of them the same way.
    fn server(status: &'static str, body: &'static str) -> (String, mpsc::Receiver<String>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let at = format!("http://{}", l.local_addr().unwrap());
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            for s in l.incoming().flatten() {
                let mut r = BufReader::new(s);
                let (mut head, mut len) = (String::new(), 0);
                loop {
                    let mut line = String::new();
                    if r.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                        break;
                    }
                    if let Some(n) = line.to_lowercase().strip_prefix("content-length:") {
                        len = n.trim().parse().unwrap();
                    }
                    head.push_str(&line);
                }
                let mut b = vec![0; len];
                r.read_exact(&mut b).unwrap();
                let _ = write!(r.get_mut(), "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
                let _ = tx.send(format!("{head}\n{}", String::from_utf8_lossy(&b)));
            }
        });
        (at, rx)
    }
    const TOKEN: &str = "123456:made-up-made-up-made-up-made-up";
    fn hide(m: &str) -> Hidden {
        Hidden { main: m.into(), token: String::new() }
    }

    #[test]
    fn messages_arrive_in_each_way() {
        let m = Message { title: "Your PC: backup needs you".into(), text: "Nothing for 3 days.".into(), urgent: true };
        let (at, got) = server("200 OK", r#"{"ok":true,"result":[{"message":{"chat":{"id":42,"first_name":"Sam"}}},{"message":{"chat":{"id":42,"first_name":"Sam"}}}]}"#);
        let c = |kind: &str| Channel { kind: kind.into(), server: at.clone(), to: "42".into(), ..Default::default() };
        send(&c("ntfy"), &Hidden { main: "iterum-abc".into(), token: "tk_1".into() }, &m).unwrap();
        let r = got.recv().unwrap();
        assert!(r.starts_with("POST / ") && r.contains("Bearer tk_1") && r.contains(r#""topic":"iterum-abc""#) && r.contains("Nothing for 3 days."), "{r}");
        send(&c("telegram"), &hide(TOKEN), &m).unwrap();
        let r = got.recv().unwrap();
        assert!(r.starts_with(&format!("POST /bot{TOKEN}/sendMessage ")) && r.contains(r#""chat_id":42"#), "{r}");
        assert_eq!(chats(&at, TOKEN).unwrap(), [("42".to_string(), "Sam".to_string())]);
        got.recv().unwrap();
        send(&c("ping"), &hide(&format!("{at}/ping/abc")), &m).unwrap();
        assert!(got.recv().unwrap().starts_with("GET /ping/abc "));

        let (at, _got) = server("401 Unauthorized", r#"{"ok":false,"description":"Unauthorized"}"#);
        let e = send(&Channel { kind: "telegram".into(), server: at, to: "42".into(), ..Default::default() }, &hide(TOKEN), &m).unwrap_err();
        assert!(e.code == Code::AuthRequired && !e.message.contains("made-up"), "a token is never in an error: {e}");
        let e = send(&Channel { kind: "telegram".into(), server: "http://127.0.0.1:1".into(), to: "42".into(), ..Default::default() }, &hide(TOKEN), &m).unwrap_err();
        assert!(e.code == Code::NetworkUnavailable && !e.message.contains("made-up"));
    }

    #[test]
    fn a_letter_goes_out() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let t = std::thread::spawn(move || {
            let mut r = BufReader::new(l.accept().unwrap().0);
            write!(r.get_mut(), "220 here\r\n").unwrap();
            let (mut all, mut text) = (String::new(), false);
            loop {
                let mut line = String::new();
                if r.read_line(&mut line).unwrap_or(0) == 0 {
                    return all;
                }
                all.push_str(&line);
                let say = match line.get(..4).unwrap_or("") {
                    _ if text && line == ".\r\n" => { text = false; "250 taken" }
                    _ if text => continue,
                    "DATA" => { text = true; "354 go on" }
                    "QUIT" => { let _ = write!(r.get_mut(), "221 bye\r\n"); return all; }
                    _ => "250 fine",
                };
                write!(r.get_mut(), "{say}\r\n").unwrap();
            }
        });
        let c = Channel { kind: "email".into(), server: "127.0.0.1".into(), port, user: "sam@example.com".into(), to: "robin@example.com".into(), ..Default::default() };
        send(&c, &hide("made up"), &Message { title: "Your PC: all is well".into(), text: "The last backup is from today.".into(), urgent: false }).unwrap();
        let all = t.join().unwrap();
        assert!(all.contains("Subject: Your PC: all is well") && all.contains("robin@example.com") && all.contains("The last backup is from today."), "{all}");
    }

    #[test]
    fn only_complete_and_encrypted_ways_are_taken() {
        let c = |kind: &str, server: &str, to: &str| Channel { kind: kind.into(), server: server.into(), to: to.into(), user: "sam@example.com".into(), ..Default::default() };
        for (c, m) in [(c("ntfy", "http://ntfy.example.com", ""), "x"), (c("ntfy", "", ""), "a b"), (c("telegram", "", ""), TOKEN), (c("telegram", "", "42"), "nonsense"), (c("email", "", "a@example.com"), "x"), (c("email", "mail.example.com", "nobody"), "x"), (c("ping", "", ""), "http://example.com/x"), (c("pigeon", "", ""), "x"), (c("ntfy", "", ""), "")] {
            assert!(check(&c, Some(m)).is_err(), "{c:?}");
        }
        assert!(check(&c("ntfy", "", ""), Some(&new_topic())).is_ok() && check(&c("ping", "", ""), Some("https://hc-ping.com/abc")).is_ok() && new_topic() != new_topic());
        let d = tempfile::tempdir().unwrap();
        let db = Db::open(&d.path().join("x.db")).unwrap();
        let a = save(&db, c("ntfy", "", ""), Some(hide("iterum-secret-topic"))).unwrap();
        save(&db, Channel { on: true, ..a.clone() }, None).unwrap();
        assert!(list(&db).unwrap()[0].on && hidden(&db, &a.id).unwrap().main == "iterum-secret-topic");
        assert!(!db.get::<String>(&format!("alert:{}", a.id)).unwrap().unwrap().contains(&crypto::hex(b"secret")));
        remove(&db, &a.id).unwrap();
        assert!(list(&db).unwrap().is_empty() && hidden(&db, &a.id).is_err());
    }

    #[test]
    fn it_speaks_up_once_and_says_when_it_is_over() {
        let t0 = 1_797_876_000;
        let s = |day: i64, last: i64, wrong: &[&str]| State { now: t0 + day * DAY, last: t0 + last * DAY, quiet_days: 3, weekly: false, pc: "Study".into(), wrong: wrong.iter().map(|w| (w.to_string(), "A drive reports a problem.".into())).collect() };
        let mut told = BTreeMap::new();
        let mut hear = |s: State| due(&s, t0, &told.clone()).into_iter().map(|(m, n)| { told = n; m.title }).filter(|t| !t.is_empty()).collect::<Vec<_>>();
        assert!(hear(s(2, 0, &[])).is_empty());
        assert_eq!(hear(s(3, 0, &[])), ["Study: backup needs you"]);
        assert!(hear(s(4, 0, &[])).is_empty(), "once is enough");
        assert_eq!(hear(s(10, 0, &[])).len(), 1, "but not for ever");
        assert_eq!(hear(s(10, 0, &["disk"])).len(), 1, "something new is said at once");
        assert!(hear(s(11, 11, &["disk"])).is_empty(), "one is over, one is not");
        assert_eq!(hear(s(11, 11, &[])), ["Study: all is well again"]);
        assert!(hear(s(12, 11, &[])).is_empty());
        assert_eq!(hear(s(15, 11, &[])).len(), 1, "it can happen again");
        // A weekly word, for people who want to notice silence.
        let w = State { weekly: true, ..s(8, 7, &[]) };
        assert_eq!(due(&w, t0, &BTreeMap::new())[0].0.text, "The last backup is from yesterday.");
        assert!(due(&State { weekly: true, ..s(6, 5, &[]) }, t0, &BTreeMap::new()).is_empty());
        assert!(due(&State { quiet_days: 0, ..s(99, 0, &[]) }, t0, &BTreeMap::new()).is_empty());
    }
}
