//! Which programs are browsers. Windows doesn't say what kind of site plays something there.

use std::ops::RangeInclusive;

/// Parts of the names that browsers use for themselves.
const NAMES: [&str; 11] = [
    "browser",
    "chrom",
    "edge",
    "firefox",
    "brave",
    "opera",
    "vivaldi",
    "duckduckgo",
    "librewolf",
    "waterfox",
    "yandex",
];
/// Too short to look for them inside of other words.
const WORDS: [&str; 6] = ["arc", "zen", "tor", "comet", "dia", "crx"];

/// Whether this app id belongs to a browser or to a website that was installed as an app.
pub fn is_browser(app_id: &str) -> bool {
    judge(app_id, &system::registered())
}

/// `registered` are the names under which browsers tell Windows about themselves.
fn judge(app_id: &str, registered: &[String]) -> bool {
    let words = words(app_id);
    let is_known = |word: &String| {
        WORDS.contains(&word.as_str()) || NAMES.iter().any(|name| word.contains(name))
    };
    words.iter().any(is_known)
        || is_hash(app_id, 12..=16)
        || is_installed_site(app_id)
        || registered.iter().any(|name| is_same(name, &words))
}

fn words(name: &str) -> Vec<String> {
    name.split(|letter: char| !letter.is_alphanumeric())
        .map(str::to_lowercase)
        .filter(|word| !word.is_empty() && word != "exe")
        .collect()
}

/// Firefox and everything made from it use a hash of their folder, without zeros at the start.
fn is_hash(text: &str, length: RangeInclusive<usize>) -> bool {
    length.contains(&text.len()) && text.bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// Edge gives them ids such as `www.example.com-5C2E9E66_pd8mbgmqs65xy!App`.
fn is_installed_site(app_id: &str) -> bool {
    let package = app_id.split('_').next().unwrap_or_default();
    package
        .rsplit_once('-')
        .is_some_and(|(site, hash)| site.contains('.') && is_hash(hash, 8..=8))
}

/// Ids often end in something about the version, and Firefox registers its name and its hash.
fn is_same(registered: &str, id: &[String]) -> bool {
    let registered = words(registered);
    let Some((name, first)) = registered.first().zip(id.first()) else {
        return false;
    };
    name.starts_with(first.as_str())
        || first.starts_with(name.as_str())
        || id.len() == 1 && registered.contains(first)
}

#[cfg(windows)]
mod system {
    use windows_registry::{CURRENT_USER, LOCAL_MACHINE};

    const BROWSERS: &str = r"Software\Clients\StartMenuInternet";

    pub fn registered() -> Vec<String> {
        [LOCAL_MACHINE, CURRENT_USER]
            .iter()
            .filter_map(|root| root.open(BROWSERS).ok())
            .flat_map(|key| {
                key.keys()
                    .map(Iterator::collect::<Vec<_>>)
                    .unwrap_or_default()
            })
            .collect()
    }
}

#[cfg(not(windows))]
mod system {
    pub fn registered() -> Vec<String> {
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn browsers_and_the_sites_in_them_are_known() {
        let ids = [
            "Chrome",
            "ChromeBeta",
            "Chrome._crx_cinhimbnkkaeohfgghhklpknlkffjgod",
            "chromium.exe",
            "MSEdge",
            "Microsoft.MicrosoftEdge.Stable_8wekyb3d8bbwe!App",
            "www.youtube.com-54E21B02_pd8mbgmqs65xy!App",
            "308046B0AF4A39CB",
            "8046B0AF4A39CB",
            "firefox.exe",
            "Brave",
            "OperaGXStable",
            "Vivaldi.ABCDEF",
            "TheBrowserCompany.Arc_ttt1ap7aakyb4!Arc",
            "DuckDuckGo.DesktopBrowser_ya2fgkz3nks94!App",
        ];
        for id in ids {
            assert!(judge(id, &[]), "{id}");
        }
    }

    #[test]
    fn players_are_no_browsers() {
        let registered = ["Google Chrome", "Firefox-308046B0AF4A39CB"].map(str::to_owned);
        let ids = [
            "Spotify.exe",
            "SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify",
            "Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic",
            "AppleInc.AppleMusicWin_nzyj5cx40ttqa!App",
            "com.squirrel.TIDAL.TIDAL",
            "foobar2000.exe",
            "vlc.exe",
        ];
        for id in ids {
            assert!(!judge(id, &registered), "{id}");
        }
    }

    #[test]
    fn browsers_that_tell_windows_about_themselves_are_known_too() {
        let registered = ["Helium".to_owned()];
        assert!(judge("Helium.Profile1", &registered));
        assert!(!judge("Helium.Profile1", &[]));
        let short = ["Firefox-B0AF4A39CB".to_owned()];
        assert!(judge("B0AF4A39CB", &short));
        assert!(!judge("deadbeef", &short));
    }
}
