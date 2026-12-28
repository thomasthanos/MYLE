//! Whether a website's name is made to be taken for one the vault knows:
//! `pаypal.com` with a Cyrillic letter, `paypa1.com`, `paypall.com`,
//! `paypal.com.sign-in.io`. Told from the names alone, on this device.

/// Names shorter than this are one letter away from too many others.
const LONG_ENOUGH: usize = 6;

/// The website in `known` that `host` could be taken for, if there is one.
/// Both sides are registrable domains' hosts (`login.example.com` is
/// `example.com`'s); a host of a known site is never a look-alike.
pub fn of<'a>(host: &str, known: impl IntoIterator<Item = &'a str>) -> Option<&'a str> {
    let host = host.trim_end_matches('.').to_lowercase();
    let own = psl::domain_str(&host)?;
    let mut found = None;
    for site in known {
        if site == own {
            return None;
        }
        if found.is_none() && taken_for(&host, own, site) {
            found = Some(site);
        }
    }
    found
}

fn taken_for(host: &str, own: &str, site: &str) -> bool {
    // The whole real name in front of another owner's: `paypal.com.sign-in.io`, `paypal-com.example`.
    let in_front = |name: &str| host.strip_prefix(name).is_some_and(|rest| rest.starts_with(['.', '-']));
    if site.contains('.') && (in_front(site) || in_front(&site.replace('.', "-"))) {
        return true;
    }
    let (Some(theirs), Some(real)) = (label(own), label(site)) else { return false };
    // The same word under another ending is mostly the same company's (amazon.de): the password check speaks for those.
    if theirs == real {
        return false;
    }
    let (seen, meant) = (skeleton(&theirs), skeleton(&real));
    seen == meant || meant.chars().count() >= LONG_ENOUGH && one_apart(&seen, &meant)
}

/// The part of a registrable domain before its suffix, as it is read
/// (`xn--pypal-4ve.com` is `pаypal`).
fn label(domain: &str) -> Option<String> {
    let first = domain.split('.').next()?;
    let (shown, _) = idna::domain_to_unicode(first);
    (!shown.is_empty()).then_some(shown)
}

/// A name with every letter and digit that passes for another made one.
fn skeleton(label: &str) -> String {
    let plain: String = label
        .chars()
        .filter(|c| *c != '-')
        .map(|c| match c {
            'а' | 'α' | 'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ạ' => 'a',
            'ь' | 'в' => 'b',
            'с' | 'ϲ' | 'ç' | 'ć' | 'č' => 'c',
            'ԁ' | 'đ' => 'd',
            'е' | 'ё' | 'ε' | 'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ẹ' => 'e',
            'ɡ' | 'ğ' | 'ġ' => 'g',
            'һ' | 'н' => 'h',
            // One stroke is as good as another in most typefaces.
            'і' | 'ι' | 'ı' | 'ì' | 'í' | 'î' | 'ï' | 'į' | '1' | 'l' | 'ӏ' | 'ł' | '|' => 'i',
            'ј' => 'j',
            'к' | 'κ' => 'k',
            'м' => 'm',
            'ո' | 'η' | 'ñ' | 'ń' => 'n',
            'о' | 'ο' | 'σ' | 'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ọ' | '0' => 'o',
            'р' | 'ρ' => 'p',
            'г' => 'r',
            'ѕ' | 'ş' | 'ș' | 'š' | '5' => 's',
            'т' | 'τ' | 'ț' => 't',
            'υ' | 'ù' | 'ú' | 'û' | 'ü' | 'ụ' => 'u',
            'ν' | 'ѵ' => 'v',
            'ω' | 'ԝ' => 'w',
            'х' | 'χ' => 'x',
            'у' | 'γ' | 'ý' | 'ÿ' => 'y',
            'ż' | 'ź' | 'ž' => 'z',
            other => other,
        })
        .collect();
    plain.replace("rn", "m").replace("vv", "w")
}

/// One letter added, left out or changed, or two next to each other swapped.
fn one_apart(a: &str, b: &str) -> bool {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let (short, long) = if a.len() <= b.len() { (&a, &b) } else { (&b, &a) };
    let same = short.iter().zip(long.iter()).take_while(|(x, y)| x == y).count();
    let (rest_short, rest_long) = (&short[same..], &long[same..]);
    match long.len() - short.len() {
        0 if rest_short.is_empty() => false,
        0 => {
            rest_short[1..] == rest_long[1..]
                || rest_short.len() > 1 && rest_short[0] == rest_long[1] && rest_short[1] == rest_long[0] && rest_short[2..] == rest_long[2..]
        }
        1 => *rest_short == rest_long[1..],
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KNOWN: [&str; 6] = ["paypal.com", "github.com", "steampowered.com", "example.co.uk", "x.com", "amazon.com"];

    #[test]
    fn a_name_made_to_be_taken_for_another_is_caught() {
        for (host, meant) in [
            // A Cyrillic a, as the browser gives it.
            ("xn--pypal-4ve.com", "paypal.com"),
            ("www.paypa1.com", "paypal.com"),
            ("paypall.com", "paypal.com"),
            ("payapl.com", "paypal.com"),
            ("paypal.com.sign-in.io", "paypal.com"),
            ("paypal-com.example", "paypal.com"),
            ("login.githud.com", "github.com"),
            ("glthub.io", "github.com"),
            ("stearnpowered.com", "steampowered.com"),
            ("steam-powered.com", "steampowered.com"),
            ("exarnple.co.uk", "example.co.uk"),
        ] {
            assert_eq!(of(host, KNOWN), Some(meant), "{host}");
        }
    }

    #[test]
    fn the_real_sites_and_plain_strangers_are_left_alone() {
        for host in [
            "paypal.com", "checkout.paypal.com", "github.com", "gist.github.com", "example.co.uk",
            // Another ending, a short name, and names two letters away or more.
            "amazon.de", "github.io", "y.com", "gitlab.com", "paypal-community.com", "stackoverflow.com", "steamcommunity.com",
            // Nothing one could own.
            "localhost", "192.168.1.1", "co.uk", "",
        ] {
            assert_eq!(of(host, KNOWN), None, "{host}");
        }
        // Known by both names: no warning, whichever comes first.
        assert_eq!(of("paypall.com", ["paypal.com", "paypall.com"]), None);
        assert_eq!(of("paypall.com", ["paypall.com", "paypal.com"]), None);
    }
}
