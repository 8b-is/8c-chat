//! Deterministic, zero-float, zero-dependency Layer-1 moderation & anti-spam gate
//! for the public AyeOS & AyeFire community chatroom (`CHAT_SITE=ayeos`).
//!
//! Runs synchronously before a message or profile is committed to the journal:
//! - Blocks hate slurs, severe profanity, harassment, violent threats, and explicit NSFW.
//! - Blocks unsolicited commercial advertising, scam/crypto/casino pitches, and URL shorteners.
//! - Allowlists official AyeOS / 8b-is / open-source technical links while pausing unknown URLs.
//! - Rejects link-stuffing and all-caps shouting blasts.

const ALLOWED_DOMAINS: &[&str] = &[
    "ayeos.com",
    "8a.is",
    "8b.is",
    "g8t.is",
    "i1.is",
    "id1.is",
    "8s.is",
    "tai.is",
    "github.com",
    "raw.githubusercontent.com",
    "youtu.be",
    "youtube.com",
    "rust-lang.org",
    "crates.io",
    "docs.rs",
    "qemu.org",
    "ietf.org",
    "rfc-editor.org",
    "ui.com",
    "minisforum.com",
    "kernel.org",
    "debian.org",
    "archlinux.org",
    "wikipedia.org",
    "en.wikipedia.org",
];

const BLOCKED_INVITE_PREFIXES: &[&str] = &[
    "t.me/",
    "telegram.me/",
    "wa.me/",
    "discord.gg/",
    "bit.ly/",
    "tinyurl.com/",
    "linktr.ee/",
    "rb.gy/",
    "goo.gl/",
    "cutt.ly/",
    "shorturl.at/",
    "onlyfans.com",
];

const BLOCKED_WORDS: &[&str] = &[
    "fuck",
    "fucker",
    "fucking",
    "motherfucker",
    "shit",
    "bullshit",
    "bitch",
    "bitches",
    "asshole",
    "bastard",
    "cunt",
    "dickhead",
    "slut",
    "whore",
    "nigger",
    "nigga",
    "faggot",
    "retard",
    "retarded",
    "kike",
    "spic",
    "chink",
    "tranny",
    "rape",
    "rapist",
    "porn",
    "pornhub",
    "xvideos",
    "xnxx",
    "onlyfans",
    "viagra",
    "cialis",
    "kys",
];

const BLOCKED_PHRASES: &[&str] = &[
    "kill yourself",
    "go die",
    "buy followers",
    "cheap seo",
    "guaranteed profit",
    "guaranteed returns",
    "crypto recovery",
    "wallet recovery service",
    "forex signal",
    "binary options",
    "airdrop claim",
    "claim your airdrop",
    "pump group",
    "pump and dump",
    "dm me on telegram",
    "message me on telegram",
    "contact me on telegram",
    "dm me on whatsapp",
    "message me on whatsapp",
    "contact me on whatsapp",
    "click link in bio",
    "check my bio",
    "make money fast",
    "earn passive income",
    "free money glitch",
    "casino bonus",
    "online casino",
    "sports betting",
    "free robux",
    "use my promo code",
    "use promo code",
    "limited time discount",
    "order now at",
    "visit our store",
    "buy now at",
    "hot singles",
    "escort service",
];

fn is_invisible(ch: char) -> bool {
    matches!(
        ch,
        '\u{200B}'
            | '\u{200C}'
            | '\u{200D}'
            | '\u{2060}'
            | '\u{FEFF}'
            | '\u{00AD}'
            | '\u{034F}'
    )
}

fn de_leet(ch: char) -> char {
    match ch {
        '0' => 'o',
        '1' | '!' => 'i',
        '3' => 'e',
        '4' | '@' => 'a',
        '5' | '$' => 's',
        '7' => 't',
        _ => ch,
    }
}

/// Normalize text for whole-word / phrase matching (preserves word boundaries).
pub fn normalize_words(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut prev_space = true;
    for ch in raw.chars() {
        if is_invisible(ch) {
            continue;
        }
        let lower = ch.to_ascii_lowercase();
        let mapped = de_leet(lower);
        if mapped.is_ascii_alphanumeric() {
            out.push(mapped);
            prev_space = false;
        } else if !prev_space {
            out.push(' ');
            prev_space = true;
        }
    }
    out.trim().to_string()
}

/// Normalize raw lowercase without leetspeak conversion (for exact URL & spam-phrase checks).
fn strip_invisible_lower(raw: &str) -> String {
    raw.chars()
        .filter(|c| !is_invisible(*c))
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

fn host_allowed(host: &str) -> bool {
    let clean = host
        .trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '.' && c != '-')
        .trim_start_matches("www.");
    if clean.is_empty() {
        return false;
    }
    ALLOWED_DOMAINS.iter().any(|allowed| {
        clean == *allowed || clean.ends_with(&format!(".{allowed}"))
    })
}

fn extract_host_from_token(tok: &str) -> Option<&str> {
    let rest = tok
        .strip_prefix("https://")
        .or_else(|| tok.strip_prefix("http://"))
        .or_else(|| tok.strip_prefix("www."))?;
    let host_port = rest.split(['/', '?', '#', ')']).next()?;
    let host = host_port.split(':').next()?;
    if host.contains('.') && host.len() >= 4 {
        Some(host)
    } else {
        None
    }
}

/// Deterministic Layer-1 moderation gate for public AyeOS community messages, names, and bios.
pub fn check_public_text(raw: &str, is_profile_field: bool) -> Result<(), &'static str> {
    let lower = strip_invisible_lower(raw);
    let normalized = normalize_words(raw);

    // 1. Profanity, slurs, and severe abuse (whole-word check to avoid false positives)
    for word in normalized.split_whitespace() {
        if BLOCKED_WORDS.contains(&word) {
            return Err("Please keep the AyeOS community welcoming and respectful — abusive or explicit language isn't allowed here.");
        }
    }

    // Also catch spaced-out slurs/profanity like "f u c k" (single-letter runs >= 4 chars)
    let words: Vec<&str> = normalized.split_whitespace().collect();
    let mut single_run = String::new();
    for w in &words {
        if w.len() == 1 {
            single_run.push_str(w);
        } else {
            if single_run.len() >= 4 && BLOCKED_WORDS.contains(&single_run.as_str()) {
                return Err("Please keep the AyeOS community welcoming and respectful — abusive or explicit language isn't allowed here.");
            }
            single_run.clear();
        }
    }
    if single_run.len() >= 4 && BLOCKED_WORDS.contains(&single_run.as_str()) {
        return Err("Please keep the AyeOS community welcoming and respectful — abusive or explicit language isn't allowed here.");
    }

    // 2. Advertising, scam, and harassment phrases
    for phrase in BLOCKED_PHRASES {
        if lower.contains(phrase) || normalized.contains(phrase) {
            return Err("Promotional spam, ads, and abusive phrases aren't allowed in the AyeOS community chat.");
        }
    }

    // 3. Blocked invite/shortener links & external URL allowlist
    for bad in BLOCKED_INVITE_PREFIXES {
        if lower.contains(bad) {
            return Err("Invite links and URL shorteners are blocked here to keep spam out.");
        }
    }

    let mut url_count: usize = 0;
    for raw_tok in lower.split_whitespace() {
        let tok = raw_tok.trim_matches(|c: char| matches!(c, '<' | '>' | '(' | ')' | '[' | ']' | '"' | '\'' | ',' | ';'));
        if let Some(host) = extract_host_from_token(tok) {
            url_count += 1;
            if is_profile_field {
                return Err("Links aren't allowed in display names or bios.");
            }
            if !host_allowed(host) {
                return Err("External promotional or unrecognized links are paused here to keep spam out. Share plain text or use official AyeOS / 8a.is / GitHub links.");
            }
        }
    }
    if url_count > 3 {
        return Err("Please keep messages to at most 3 links to prevent spam.");
    }

    // 4. All-caps shouting spam blast (long messages with zero lowercase letters)
    if !is_profile_field {
        let upper = raw.chars().filter(|c| c.is_ascii_uppercase()).count();
        let lower_cnt = raw.chars().filter(|c| c.is_ascii_lowercase()).count();
        if upper >= 45 && lower_cnt == 0 {
            return Err("Please turn off Caps Lock — all-caps spam blasts aren't allowed here.");
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allows_normal_technical_discussion_and_official_links() {
        assert!(check_public_text(
            "Hello! I booted AyeFire seq=125 in QEMU and checked https://8a.is/ayeos/faq and https://ayeos.com/#download — works great!",
            false
        )
        .is_ok());
        assert!(check_public_text(
            "Does this class pass the assert on Intel I226-V shell scripts? Compare with OpenWrt.",
            false
        )
        .is_ok());
        assert!(check_public_text("Chris", true).is_ok());
    }

    #[test]
    fn blocks_spam_ads_shorteners_and_unrecognized_links() {
        assert!(check_public_text("Check out https://cheap-crypto-pump.biz/offer now!", false).is_err());
        assert!(check_public_text("Join t.me/fastprofits for guaranteed returns", false).is_err());
        assert!(check_public_text("DM me on Telegram for cheap SEO and buy followers", false).is_err());
        assert!(check_public_text("Visit www.spamstore.example", true).is_err());
    }

    #[test]
    fn blocks_abuse_profanity_and_leetspeak_evasion() {
        assert!(check_public_text("you are a fucking idiot", false).is_err());
        assert!(check_public_text("sh1t router", false).is_err());
        assert!(check_public_text("f u c k off", false).is_err());
        assert!(check_public_text("go kill yourself", false).is_err());
        assert!(check_public_text("BUY CHEAP FOLLOWERS NOW VISIT OUR STORE CLICK RIGHT HERE TODAY", false).is_err());
    }
}
